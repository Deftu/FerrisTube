#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    // YouTube couldn't be reached.
    Offline,
    // YouTube doesn't know the code, or not any more.
    WrongCode,
    // YouTube isn't open on the TV.
    TvOff,
    // The TV was found, and doesn't answer.
    NotReached,
    // It answers, and doesn't open YouTube.
    NotOpened,
    // YouTube doesn't want to connect the two.
    Refused,
    // The connection was there and is gone for good.
    Lost,
    // Somebody closed YouTube on the TV.
    Closed,
    TooMany,
}
