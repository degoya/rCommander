//! The two keys of opening the vault through the system (RC-130-104) as canaries: the random one the
//! keychain holds and the vault's own, derived here as the vault derives it.

use std::sync::{Arc, Mutex, PoisonError};

use argon2::{Algorithm, Argon2, Params, Version};
use rc_db::Db;
use rc_engine::{DeviceKey, Engine, Keychain, KeychainError, SystemOpening};

use super::{encodings::Needles, setup::MASTER};
use crate::test_support::Fixture;

/// A keychain whose entry the sweep may look at.
#[derive(Default)]
struct Kept(Mutex<Vec<u8>>);

#[async_trait::async_trait]
impl Keychain for Kept {
    async fn look(&self) -> Result<(), KeychainError> {
        Ok(())
    }

    async fn store(&self, _entry: &str, key: DeviceKey) -> Result<(), KeychainError> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = key.to_vec();
        Ok(())
    }

    async fn read(&self, _entry: &str) -> Result<DeviceKey, KeychainError> {
        let key = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(DeviceKey::new(key.clone()))
    }

    async fn delete(&self, _entry: &str) -> Result<(), KeychainError> {
        Ok(())
    }
}

/// Switches it on, opens the vault with it in a second engine - what both log and answer is swept - and
/// answers every form of both keys.
pub async fn switched_on(engine: &Engine, db: &Db) -> Needles {
    let keychain = Arc::new(Kept::default());
    engine.attach_system_unlock(keychain.clone()).await;
    engine
        .switch_system_unlock_on(&MASTER.into())
        .await
        .expect("switched on");
    let later = Fixture::new()
        .with_db(db.clone())
        .with_vault()
        .build()
        .await;
    later.engine.attach_system_unlock(keychain.clone()).await;
    let attempt = later.engine.system_attempt().expect("the one try");
    assert_eq!(attempt.run().await, SystemOpening::Opened);
    let device = keychain
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let meta = db.vault_meta().await.expect("read").expect("a vault");
    let cost = |value| u32::try_from(value).expect("a cost");
    let params = Params::new(
        cost(meta.m_cost_kib),
        cost(meta.t_cost),
        cost(meta.p_cost),
        Some(32),
    );
    let params = params.expect("params");
    let mut key = vec![0; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(MASTER.as_bytes(), &meta.salt, &mut key)
        .expect("derived");
    assert_eq!(device.len(), 32);
    Needles::of_keys(&[device, key])
}
