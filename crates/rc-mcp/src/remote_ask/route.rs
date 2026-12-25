//! Where a stored connection leads, as a question names it: its address, the jump hosts on the
//! way and the proxy in front.

use rc_db::Db;
use rc_engine::{Connection, MAX_JUMPS};

/// Where a stored connection leads: user, host and port, and the same of each jump host on the
/// way (RC-130-31); then the proxy its first connection goes through (RC-130-76).
pub(super) async fn route(db: &Db, connection: &Connection) -> String {
    let mut route = login(db, connection).await;
    let mut next = connection.jump_id;
    let mut proxy = connection.proxy_id;
    for _ in 0..MAX_JUMPS {
        let Some(id) = next else { break };
        let Ok(jump) = db.connection(id).await else {
            route.push_str(&format!(", via connection {}", id.0));
            break;
        };
        route.push_str(", via ");
        route.push_str(&login(db, &jump).await);
        next = jump.jump_id;
        proxy = jump.proxy_id;
    }
    if let Some(id) = proxy {
        let named = match db.proxy(id).await {
            Ok(proxy) => address(&proxy.host, proxy.port),
            Err(_) => id.0.to_string(),
        };
        route.push_str(&format!(", via proxy {named}"));
    }
    route
}

/// `user@host:port`; the user of its shared credential where the connection names none, no user
/// where neither does.
async fn login(db: &Db, connection: &Connection) -> String {
    let at = address(&connection.host, connection.port);
    let user = match &connection.username {
        Some(user) => Some(user.clone()),
        None => match db.credential_of(connection.id).await {
            Ok(credential) => credential.and_then(|credential| credential.username),
            Err(_) => None,
        },
    };
    match user {
        Some(user) => format!("{user}@{at}"),
        None => at,
    }
}

/// `host:port`, an IPv6 address in brackets.
pub(crate) fn address(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}
