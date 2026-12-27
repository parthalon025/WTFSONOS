//! Run by the uninstaller before it deletes files. Belongs to lane installer.

use wtfsonos_core::{Error, Result};

pub fn run() -> Result<()> {
    Err(Error::NotImplemented("uninstall clean-up"))
}
