use anyhow::{Context, Result, bail};
use discord_rich_presence::activity::Activity;
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};

const CLOSED: u32 = 2;

// Discord on this computer. It forgets the status when this closes, or when the app exits.
pub struct Connection(DiscordIpcClient);

impl Connection {
    pub fn open(application: &str) -> Result<Self> {
        let mut client = DiscordIpcClient::new(application);
        client.connect().context("Discord isn't running")?;
        Ok(Self(client))
    }

    pub fn show(&mut self, activity: Activity<'_>) -> Result<()> {
        self.0.set_activity(activity)?;
        // Unread answers would pile up until Discord stops listening.
        let (kind, answer) = self.0.recv()?;
        if kind == CLOSED {
            bail!("Discord closed the connection: {}", answer["message"]);
        }
        if answer["evt"] == "ERROR" {
            bail!("Discord refused the status: {}", answer["data"]["message"]);
        }
        Ok(())
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        // It's closed either way.
        let _ = self.0.close();
    }
}
