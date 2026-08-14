//! Shared application state.

use std::sync::Arc;

use crate::auth::SessionStore;
use crate::config::Config;
use crate::services::chain::ChainService;
use crate::services::lightning::LightningService;
use crate::services::store::Store;
use crate::services::wallet::WalletService;

pub struct AppState {
    pub config: Config,
    pub sessions: SessionStore,
    #[allow(dead_code)]
    pub store: Store,
    pub chain: ChainService,
    pub lightning: LightningService,
    pub wallets: WalletService,
}

impl AppState {
    pub fn new(config: Config, store: Store) -> Arc<Self> {
        let chain = ChainService::from_config(&config);
        let lightning = LightningService::from_config(&config);
        let wallets = WalletService::new(
            store.clone(),
            chain.clone(),
            config.server.data_dir.clone(),
        );
        Arc::new(Self {
            config,
            sessions: SessionStore::new(),
            store,
            chain,
            lightning,
            wallets,
        })
    }
}
