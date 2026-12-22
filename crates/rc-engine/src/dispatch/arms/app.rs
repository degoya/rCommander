//! `Engine::dispatch` for the `app` group (`registry/app.rs`).

/// The `app` group's arms, in the order of its rows (`dispatch/arms.rs`).
macro_rules! arms {
    ($next:ident, $state:tt, $self:ident, { $($done:tt)* }) => {
        $next! { $state, $self, { $($done)*
            Command::About {} => Ok(Outcome::About(crate::about::about())),
            Command::MakePortable {} => on_heap(|| $self.make_portable()).await,
            Command::Quit {} => Ok(on_heap(|| $self.quit()).await),
        } }
    };
}
pub(crate) use arms;
