//! `Engine::dispatch` for the `inventory` group (`registry/inventory.rs`, RC-100-39).

/// The `inventory` group's arms, in the order of its rows (`dispatch/arms.rs`).
macro_rules! arms {
    ($next:ident, $state:tt, $self:ident, { $($done:tt)* }) => {
        $next! { $state, $self, { $($done)*
            Command::RefreshInventory { source, preview } => {
                on_heap(|| {
                    $self.refresh_inventory(source, preview, endpoint_rule())
                })
                .await
            }
            Command::DeleteInventorySource { source } => {
                on_heap(|| $self.delete_inventory_source(source)).await
            }
            Command::SaveInventorySource(request) => {
                on_heap(|| $self.save_inventory_source(request)).await
            }
            Command::ListInventorySources {} => on_heap(|| $self.list_inventory_sources()).await,
            Command::TakeOverAddresses { addresses } => {
                on_heap(|| $self.take_over_addresses(&addresses)).await
            }
        } }
    };
}
pub(crate) use arms;
