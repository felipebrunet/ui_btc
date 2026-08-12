//! Shared application state.

use std::sync::Arc;

use crate::auth::SessionStore;
use crate::config::Config;
use crate::services::bitcoin::BitcoinService;
use crate::services::lightning::LightningService;
use crate::services::store::Store;
use crate::services::wallet::WalletService;

pub struct AppState {
    pub config: Config,
    pub sessions: SessionStore,
    #[allow(dead_code)]
    pub store: Store,
    pub bitcoin: BitcoinService,
    pub lightning: LightningService,
    pub wallets: WalletService,
}

impl AppState {
    pub fn new(config: Config, store: Store) -> Arc<Self> {
        let bitcoin = BitcoinService::new(config.bitcoind.clone(), config.chain);
        let lightning = LightningService::from_config(&config);
        let wallets = WalletService::new(
            store.clone(),
            bitcoin.clone(),
            config.server.data_dir.clone(),
        );
        Arc::new(Self {
            config,
            sessions: SessionStore::new(),
            store,
            bitcoin,
            lightning,
            wallets,
        })
    }
}
