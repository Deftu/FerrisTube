use std::sync::Arc;

use ferristube_update::{Edition, Installer, Order, Prepared, Problem, Source, Version, client_builder};

use crate::copy::Copy;
use crate::update::Update;

struct Putter {
    copy: Copy,
    hidden: &'static str,
}

struct Put {
    update: Update,
    hidden: &'static str,
}

impl Copy {
    // `hidden` is the argument with which the program starts without its window.
    pub fn edition(self, source: Source, running: Version, hidden: &'static str) -> Edition {
        Edition {
            source,
            client: client_builder(),
            running,
            kind: self.kind,
            system: self.system.clone(),
            room_to_install: self.room_to_install,
            by_hand: self.by_hand,
            installer: Arc::new(Putter { copy: self, hidden }),
        }
    }
}

impl Installer for Putter {
    fn prepare(&self, order: &Order) -> Result<Box<dyn Prepared>, Problem> {
        let update = self.copy.prepare(&order.package, &order.path, &order.version)?;
        Ok(Box::new(Put { update, hidden: self.hidden }))
    }
}

impl Prepared for Put {
    fn finish_at_exit(self: Box<Self>, is_hidden: bool) {
        self.update.finish_at_exit(is_hidden.then(|| self.hidden.into()).into_iter().collect());
    }

    fn keep(self: Box<Self>) {
        self.update.keep();
    }
}
