use iroh::endpoint::{Connection, ConnectionError, VarInt};

// Why a device ends a connection. The numbers cross the link, so they never change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Closing {
    Off = 1,
    NotPaired = 2,
    // The other one was connected already, by another connection.
    Spare = 3,
    OtherVersion = 4,
    TooLarge = 5,
    TooMuch = 6,
    Ignored = 7,
    Broken = 8,
    WrongCode = 20,
    Rejected = 21,
    Paired = 22,
    Failed = 23,
    // Both called each other at once, and the other call goes on.
    Crossed = 24,
}

impl Closing {
    const ALL: [Self; 13] = [
        Self::Off,
        Self::NotPaired,
        Self::Spare,
        Self::OtherVersion,
        Self::TooLarge,
        Self::TooMuch,
        Self::Ignored,
        Self::Broken,
        Self::WrongCode,
        Self::Rejected,
        Self::Paired,
        Self::Failed,
        Self::Crossed,
    ];

    pub fn close(self, connection: &Connection) {
        connection.close(VarInt::from_u32(self as u32), b"");
    }

    // What the other side gave as its reason.
    pub fn of(error: &ConnectionError) -> Option<Self> {
        let ConnectionError::ApplicationClosed(close) = error else { return None };
        Self::ALL.into_iter().find(|&reason| VarInt::from_u32(reason as u32) == close.error_code)
    }
}
