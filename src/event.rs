//! Progress reports from long-running work.

use crate::remote::Package;

#[derive(Clone, Debug)]
pub enum Event {
    /// A plain sentence about what is happening now.
    Step(String),
    /// An update was planned: every package, and whether it has to be downloaded.
    Plan {
        version: String,
        packages: Vec<(Package, bool)>,
    },
    /// Bytes received so far for the package with this checksum.
    Received { md5: String, bytes: u64 },
    /// The package with this checksum is in place.
    Placed { md5: String },
}

pub type Sink<'a> = &'a (dyn Fn(Event) + Send + Sync);

pub fn step(sink: Sink, text: impl Into<String>) {
    sink(Event::Step(text.into()));
}
