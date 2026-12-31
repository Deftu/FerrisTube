use std::time::{Duration, Instant};

use ferristube_link::Command;

const ANSWER_TIME: Duration = Duration::from_millis(1500);

// What another device was told last, while its answer may still be on the way.
pub struct JustTold<T>(Option<(T, Command, Instant)>);

impl<T> Default for JustTold<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T: PartialEq> JustTold<T> {
    pub fn note(&mut self, target: T, command: Command) {
        self.0 = Some((target, command, Instant::now()));
    }

    pub fn of(&self, target: &T) -> Option<&Command> {
        let (told, command, at) = self.0.as_ref()?;
        (told == target && at.elapsed() < ANSWER_TIME).then_some(command)
    }
}
