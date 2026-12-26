//! The change notices of servers that send them only to a subscription.

use std::sync::Arc;
use std::time::Duration;

use rmcp::RoleClient;
use rmcp::model::{ProtocolVersion, ServerNotification, SubscriptionFilter};
use rmcp::service::Peer;

use super::handler::{ClientEvents, ServerList};

const MAX_DELAY: Duration = Duration::from_secs(60);

/// The lists whose changes the server announces to a subscription.
fn filter(peer: &Peer<RoleClient>) -> Option<SubscriptionFilter> {
    let info = peer.peer_info()?;
    if info.protocol_version.as_str() < ProtocolVersion::V_2026_07_28.as_str() {
        return None;
    }
    let able = &info.capabilities;
    let mut filter = SubscriptionFilter::builder();
    let mut any = false;
    if able.tools.as_ref().and_then(|tools| tools.list_changed) == Some(true) {
        (filter, any) = (filter.tools_list_changed(), true);
    }
    if able
        .resources
        .as_ref()
        .and_then(|resources| resources.list_changed)
        == Some(true)
    {
        (filter, any) = (filter.resources_list_changed(), true);
    }
    if able
        .prompts
        .as_ref()
        .and_then(|prompts| prompts.list_changed)
        == Some(true)
    {
        (filter, any) = (filter.prompts_list_changed(), true);
    }
    any.then(|| filter.build())
}

/// Listens until the connection ends. A subscription that breaks is opened again, and everything is
/// loaded anew because changes may have been missed.
pub(super) async fn listen(peer: Peer<RoleClient>, events: Arc<dyn ClientEvents>) {
    let Some(filter) = filter(&peer) else { return };
    let Ok(mut subscription) = peer.listen(filter.clone()).await else {
        return;
    };
    let mut delay = Duration::from_secs(1);
    loop {
        while let Ok(Some(notification)) = subscription.next().await {
            let list = match notification {
                ServerNotification::ToolListChangedNotification(_) => ServerList::Tools,
                ServerNotification::ResourceListChangedNotification(_) => ServerList::Resources,
                ServerNotification::PromptListChangedNotification(_) => ServerList::Prompts,
                _ => continue,
            };
            events.list_changed(list);
        }
        subscription = loop {
            tokio::time::sleep(delay).await;
            delay = MAX_DELAY.min(delay * 2);
            if let Ok(subscription) = peer.listen(filter.clone()).await {
                break subscription;
            }
        };
        for list in [
            ServerList::Tools,
            ServerList::Resources,
            ServerList::Prompts,
        ] {
            events.list_changed(list);
        }
    }
}
