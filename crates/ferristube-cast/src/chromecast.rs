use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use prost::Message as _;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, aws_lc_rs, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, Error, SignatureScheme};
use serde_json::{Value, from_str, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::{interval, timeout};
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

use crate::problem::Problem;
use crate::screen::ScreenId;

const CONNECT: Duration = Duration::from_secs(6);
const PATIENCE: Duration = Duration::from_secs(40);
const ASK_EVERY: Duration = Duration::from_secs(3);
const LONGEST: usize = 64 << 10;
const YOUTUBE: &str = "233637DE";
const ME: &str = "sender-0";
const DEVICE: &str = "receiver-0";

const CONNECTION: &str = "urn:x-cast:com.google.cast.tp.connection";
const HEARTBEAT: &str = "urn:x-cast:com.google.cast.tp.heartbeat";
const RECEIVER: &str = "urn:x-cast:com.google.cast.receiver";
const YOUTUBE_APP: &str = "urn:x-cast:com.google.youtube.mdx";

#[derive(Clone, PartialEq, prost::Message)]
struct CastMessage {
    #[prost(int32, required, tag = "1")]
    version: i32,
    #[prost(string, required, tag = "2")]
    from: String,
    #[prost(string, required, tag = "3")]
    to: String,
    #[prost(string, required, tag = "4")]
    namespace: String,
    // 0 is for text.
    #[prost(int32, required, tag = "5")]
    kind: i32,
    #[prost(string, optional, tag = "6")]
    text: Option<String>,
}

struct Device {
    stream: TlsStream<TcpStream>,
    buffer: Vec<u8>,
}

// Opens YouTube on a Chromecast, and asks it which screen that is. Everything else then goes through YouTube.
pub async fn open_youtube(address: SocketAddr) -> Result<ScreenId, Problem> {
    let mut device = match timeout(CONNECT, Device::connect(address)).await {
        Ok(Ok(device)) => device,
        Ok(Err(error)) => {
            log::warn!("no connection to the Chromecast: {error:#}");
            return Err(Problem::NotReached);
        }
        Err(_) => return Err(Problem::NotReached),
    };
    match timeout(PATIENCE, device.open_youtube()).await {
        Ok(Ok(screen)) => Ok(screen),
        Ok(Err(error)) => {
            log::warn!("the Chromecast doesn't open YouTube: {error:#}");
            Err(Problem::NotOpened)
        }
        Err(_) => Err(Problem::NotOpened),
    }
}

impl Device {
    async fn connect(address: SocketAddr) -> Result<Self> {
        let provider = Arc::new(aws_lc_rs::default_provider());
        let config = ClientConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(OwnCertificate(provider)))
            .with_no_client_auth();
        let stream = TcpStream::connect(address).await?;
        let stream = TlsConnector::from(Arc::new(config)).connect(ServerName::from(address.ip()), stream).await?;
        Ok(Self { stream, buffer: Vec::new() })
    }

    async fn send(&mut self, to: &str, namespace: &str, message: Value) -> Result<()> {
        let message = CastMessage {
            version: 0,
            from: ME.into(),
            to: to.into(),
            namespace: namespace.into(),
            kind: 0,
            text: Some(message.to_string()),
        };
        let message = message.encode_to_vec();
        self.stream.write_all(&u32::try_from(message.len())?.to_be_bytes()).await?;
        self.stream.write_all(&message).await?;
        Ok(self.stream.flush().await?)
    }

    // Keeps what it has read so far if nobody waits for the rest.
    async fn receive(&mut self) -> Result<CastMessage> {
        loop {
            if let Some((length, rest)) = self.buffer.split_first_chunk() {
                let length = u32::from_be_bytes(*length) as usize;
                ensure!(length <= LONGEST, "a message is too long");
                if let Some(message) = rest.get(..length) {
                    let message = CastMessage::decode(message);
                    self.buffer.drain(..size_of::<u32>() + length);
                    return Ok(message?);
                }
            }
            ensure!(self.stream.read_buf(&mut self.buffer).await? > 0, "it closed the connection");
        }
    }

    async fn open_youtube(&mut self) -> Result<ScreenId> {
        let hello = json!({"type": "CONNECT", "origin": {}, "userAgent": "FerrisTube"});
        self.send(DEVICE, CONNECTION, hello.clone()).await?;
        self.send(DEVICE, RECEIVER, json!({"type": "GET_STATUS", "requestId": 1})).await?;
        let mut app: Option<String> = None;
        let mut is_launched = false;
        let mut again = interval(ASK_EVERY);
        loop {
            let message = tokio::select! {
                _ = again.tick(), if app.is_some() => {
                    let app = app.as_deref().expect("it's only asked once it's there");
                    self.send(app, YOUTUBE_APP, json!({"type": "getMdxSessionStatus"})).await?;
                    continue;
                }
                message = self.receive() => message?,
            };
            let Some(said) = message.text.as_deref().and_then(|text| from_str::<Value>(text).ok()) else { continue };
            match (message.namespace.as_str(), said["type"].as_str().unwrap_or_default()) {
                (HEARTBEAT, "PING") => self.send(&message.from, HEARTBEAT, json!({"type": "PONG"})).await?,
                (RECEIVER, "RECEIVER_STATUS") if app.is_none() => match running_youtube(&said["status"]) {
                    Some(transport) => {
                        self.send(&transport, CONNECTION, hello.clone()).await?;
                        app = Some(transport);
                        again.reset_immediately();
                    }
                    None if !is_launched => {
                        is_launched = true;
                        // The second kind is YouTube's own app on a TV with Google TV.
                        let kinds = json!(["WEB", "ANDROID_TV"]);
                        let launch =
                            json!({"type": "LAUNCH", "requestId": 2, "appId": YOUTUBE, "supportedAppTypes": kinds});
                        self.send(DEVICE, RECEIVER, launch).await?;
                    }
                    None => {}
                },
                (RECEIVER, "LAUNCH_ERROR") => bail!("it says {}", said["reason"]),
                (CONNECTION, "CLOSE") if app.as_ref() == Some(&message.from) => bail!("YouTube was closed there"),
                (YOUTUBE_APP, "mdxSessionStatus") => {
                    let screen = said["data"]["screenId"].as_str().and_then(ScreenId::new);
                    return screen.context("it doesn't say which screen it is");
                }
                _ => {}
            }
        }
    }
}

// Where to talk to it, once it listens. TVs with Google TV give their own app another ID.
fn running_youtube(status: &Value) -> Option<String> {
    let app = status["applications"].as_array()?.iter().find(|app| {
        let is_youtube = app["appId"] == YOUTUBE || app["universalAppId"] == YOUTUBE;
        let talks = app["namespaces"].as_array().is_some_and(|all| all.iter().any(|it| it["name"] == YOUTUBE_APP));
        is_youtube && talks
    })?;
    app["transportId"].as_str().map(str::to_owned)
}

// Chromecasts make their own certificates, so nobody vouches for them. All that one is told here is to open YouTube.
#[derive(Debug)]
struct OwnCertificate(Arc<CryptoProvider>);

impl ServerCertVerifier for OwnCertificate {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(message, certificate, signed, &self.0.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(message, certificate, signed, &self.0.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}
