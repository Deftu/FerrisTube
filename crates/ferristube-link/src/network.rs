use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use iroh::address_lookup::AddrFilter;
use iroh::dns::{DnsResolver, FallbackMode};
use iroh::endpoint::presets::Minimal;
use iroh::endpoint::{Connection, IdleTimeout, NetReportConfig, PortmapperConfig, QuicTransportConfig, VarInt};
use iroh::tls::default_provider;
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, RelayUrl, SecretKey, TransportAddr, Watcher};
use rustls::NamedGroup;
use tokio::sync::Semaphore;
use tokio::sync::mpsc::Sender;
use tokio::task::AbortHandle;
use tokio::time::timeout;

use crate::code::{MAX_ADDRESSES, is_local};
use crate::door::Door;
use crate::engine::Inner;
use crate::places::Network as Place;

pub const LINK: &[u8] = b"ferristube/link";
pub const PAIR: &[u8] = b"ferristube/pair";

// After this long a device that vanished counts as gone. iroh asks for a sign of life every 5 seconds.
const SILENCE: Duration = Duration::from_secs(12);
const MAX_HANDSHAKES: usize = 8;
const HANDSHAKE: Duration = Duration::from_secs(10);
const WINDOW: u32 = 64 * 1024;
// Belongs to nobody (RFC 5737). Nothing is sent there.
const ELSEWHERE: (Ipv4Addr, u16) = (Ipv4Addr::new(192, 0, 2, 1), 9);

#[derive(Clone)]
pub struct Route {
    pub relays: Vec<RelayUrl>,
    // The network to stay on. None is all of them.
    pub only_on: Option<Ipv4Addr>,
}

pub struct Network {
    pub endpoint: Endpoint,
    only_on: Option<Ipv4Addr>,
    tasks: [AbortHandle; 2],
}

impl Network {
    // No lookup service is told that this device exists. Others find it at the addresses they know and through the
    // relays, which are the same on every device. `report` is what a new connection is, for the engine. Without a door,
    // everybody who calls is let in.
    pub async fn open(
        key: SecretKey,
        port: u16,
        route: &Route,
        alpn: &[u8],
        door: Option<Arc<Door>>,
        report: impl Fn(Connection) -> Inner + Send + Sync + 'static,
        inner: Sender<Inner>,
    ) -> Result<Self> {
        let endpoint = match bind(key.clone(), port, route, alpn, door.is_some()).await {
            Err(error) if port != 0 => {
                log::info!("the port from last time is taken: {error:#}");
                bind(key, 0, route, alpn, door.is_some()).await?
            }
            bound => bound?,
        };
        let accepting = tokio::spawn(accept(endpoint.clone(), door, Arc::new(report), inner.clone())).abort_handle();
        let watching = tokio::spawn(watch(endpoint.clone(), inner)).abort_handle();
        Ok(Self { endpoint, only_on: route.only_on, tasks: [accepting, watching] })
    }

    pub fn port(&self) -> Option<u16> {
        self.endpoint.bound_sockets().iter().find(|address| address.is_ipv4()).map(SocketAddr::port)
    }

    pub fn local_addresses(&self) -> Vec<SocketAddr> {
        let address = self.endpoint.addr();
        let mut local: Vec<_> = address.ip_addrs().copied().filter(|address| is_local(address.ip())).collect();
        let usual = self.usual_address();
        local.sort_by_key(|address| (Some(address.ip()) != usual, address.is_ipv6()));
        local.truncate(MAX_ADDRESSES);
        local
    }

    // Which network this is, as well as that can be told without asking for the person's location.
    pub fn place(&self) -> Option<Place> {
        match self.usual_address()? {
            IpAddr::V4(ip) if is_local(ip.into()) => ip.octets().first_chunk().copied(),
            _ => None,
        }
    }

    // The one that this device uses for everything else. Virtual machines and the like bring networks of their own.
    fn usual_address(&self) -> Option<IpAddr> {
        if let Some(only) = self.only_on {
            return Some(only.into());
        }
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
        socket.connect(ELSEWHERE).ok()?;
        Some(socket.local_addr().ok()?.ip())
    }

    // The others are told, which takes a moment, but nothing has to wait for it.
    pub fn close(self) -> impl Future<Output = ()> + Send + 'static {
        let endpoint = self.endpoint.clone();
        drop(self);
        async move { endpoint.close().await }
    }
}

impl Drop for Network {
    fn drop(&mut self) {
        self.tasks.iter().for_each(AbortHandle::abort);
    }
}

// The other device waits at one of the relays, and this one can't know which.
pub fn address(id: EndpointId, known: &[SocketAddr], relays: &[RelayUrl]) -> EndpointAddr {
    let known = known.iter().copied().map(TransportAddr::Ip);
    EndpointAddr::from_parts(id, known.chain(relays.iter().cloned().map(TransportAddr::Relay)))
}

async fn bind(key: SecretKey, port: u16, route: &Route, alpn: &[u8], has_door: bool) -> Result<Endpoint> {
    let transport = QuicTransportConfig::builder()
        .max_idle_timeout(Some(IdleTimeout::try_from(SILENCE)?))
        .max_concurrent_bidi_streams(VarInt::from_u32(1))
        .max_concurrent_uni_streams(VarInt::from_u32(0))
        .datagram_receive_buffer_size(None)
        .stream_receive_window(VarInt::from_u32(WINDOW))
        .receive_window(VarInt::from_u32(WINDOW))
        .build();
    // Public name servers would learn about FerrisTube. They're for systems that name none of their own.
    let names = DnsResolver::builder().with_system_defaults().with_fallback_mode(FallbackMode::IfSystemEmpty).build();
    let relays = if route.relays.is_empty() { RelayMode::Disabled } else { RelayMode::custom(route.relays.clone()) };
    let mut report = NetReportConfig::default();
    report.captive_portal_check = false;

    let mut builder = Endpoint::builder(Minimal)
        .secret_key(key)
        .alpns(vec![alpn.to_vec()])
        .clear_address_lookup()
        .addr_filter(AddrFilter::relay_only())
        .relay_mode(relays)
        .dns_resolver(names)
        .net_report_config(report)
        .portmapper_config(PortmapperConfig::Disabled)
        .transport_config(transport);
    if has_door {
        // The door only reads the first packet of a call. If iroh is built with the key exchange that also withstands
        // quantum computers, a call needs two.
        let mut provider = (*default_provider()).clone();
        provider.kx_groups.retain(|group| group.name() == NamedGroup::X25519);
        builder = builder.crypto_provider(Arc::new(provider));
    }
    if route.only_on.is_some() {
        builder = builder.clear_ip_transports();
    }
    builder.bind_addr((route.only_on.unwrap_or(Ipv4Addr::UNSPECIFIED), port))?.bind().await.context("no network")
}

async fn accept(
    endpoint: Endpoint,
    door: Option<Arc<Door>>,
    report: Arc<impl Fn(Connection) -> Inner + Send + Sync + 'static>,
    inner: Sender<Inner>,
) {
    let free = Arc::new(Semaphore::new(MAX_HANDSHAKES));
    while let Some(incoming) = endpoint.accept().await {
        if door.as_ref().is_some_and(|door| !door.lets_in(&incoming)) {
            incoming.ignore();
            continue;
        }
        let Ok(place) = free.clone().try_acquire_owned() else {
            incoming.refuse();
            continue;
        };
        let (report, inner) = (report.clone(), inner.clone());
        tokio::spawn(async move {
            let _place = place;
            let connection: Option<Connection> = timeout(HANDSHAKE, incoming).await.ok().and_then(Result::ok);
            if let Some(connection) = connection {
                let _ = inner.send(report(connection)).await;
            }
        });
    }
}

async fn watch(endpoint: Endpoint, inner: Sender<Inner>) {
    let mut addresses = endpoint.watch_addr();
    while addresses.updated().await.is_ok() {
        if inner.send(Inner::Moved { endpoint: endpoint.id() }).await.is_err() {
            return;
        }
    }
}
