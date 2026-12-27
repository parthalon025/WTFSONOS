use wtfsonos_core::{Caller, Result, store::Store};
use wtfsonos_mcp::Services;

use crate::{block_on, log, state};

pub fn run() -> Result<()> {
    log::to_stderr();
    let store = Store::new(Store::default_folder()?);
    block_on(async {
        wtfsonos_mcp::serve_stdio(Services {
            controller: state::controller(Caller::Assistant, store.clone())?,
            pc_audio: wtfsonos_pc_audio::connect_to_app(),
            store,
        })
        .await
    })
}
