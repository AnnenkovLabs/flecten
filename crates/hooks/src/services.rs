//! The services of a session: the built-in steps with the layers of the loaded modules on top.

use std::collections::{HashMap, HashSet};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};

use fl_base::{BoxFuture, Error, Result};
use fl_ports::{
    HarnessService, OnDrop, ServiceCall, ServiceLayer, ServiceLayers, ServiceNext,
    ServiceRegistration, ServiceReply, Services, ServicesFactory,
};
use fl_proto::modules::{ModuleServiceMode, ModuleServiceView};
use futures_util::Stream;
use futures_util::stream::BoxStream;
use serde_json::Value;

/// The layers one running call was composed from.
#[derive(Clone)]
struct Snapshot {
    layers: Arc<[Arc<dyn ServiceLayer>]>,
    active: Arc<AtomicBool>,
}

struct Registry {
    current: ServiceLayers,
    pinned: Option<Snapshot>,
}

/// Holds the layers of one call loaded.
struct Lease {
    holds: Vec<OnDrop>,
    active: Arc<AtomicBool>,
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.active.store(false, Ordering::SeqCst);
        while self.holds.pop().is_some() {}
    }
}

/// The services over the layers that `layers` reads.
pub fn services(layers: ServiceLayers) -> Arc<dyn Services> {
    Arc::new(Registry {
        current: layers,
        pinned: None,
    })
}

/// `services` in the form the module runtime takes it.
pub fn services_factory() -> ServicesFactory {
    Arc::new(services)
}

impl Registry {
    fn running(&self) -> Option<&Snapshot> {
        self.pinned
            .as_ref()
            .filter(|snapshot| snapshot.active.load(Ordering::SeqCst))
    }

    /// The layers a call made now would use, and whether they are those of a running call.
    fn layers(&self) -> (Arc<[Arc<dyn ServiceLayer>]>, bool) {
        match self.running() {
            Some(snapshot) => (Arc::clone(&snapshot.layers), true),
            None => ((self.current)().into(), false),
        }
    }

    fn registrations(&self, id: &str) -> Vec<(String, ServiceRegistration)> {
        let mut found = Vec::new();
        for layer in self.layers().0.iter() {
            let matching = layer.registrations().into_iter().filter(|r| r.id == id);
            found.extend(matching.map(|r| (layer.owner().to_owned(), r)));
        }
        found
    }
}

fn builtin(id: &str) -> Option<&'static str> {
    HarnessService::ALL
        .iter()
        .map(|service| service.as_str())
        .find(|known| *known == id)
}

/// The step a registration builds on `previous`.
fn layered(
    owner: &str,
    registration: ServiceRegistration,
    previous: Option<ServiceNext>,
) -> Result<ServiceNext> {
    let below = match registration.mode {
        ModuleServiceMode::Wrap => Some(previous.ok_or_else(|| {
            Error::invalid(format!(
                "Missing service {} required by {owner}",
                registration.id
            ))
        })?),
        ModuleServiceMode::Provide | ModuleServiceMode::Replace => None,
    };
    let handler = registration.handler;
    Ok(Arc::new(move |call| handler.call(call, below.clone())))
}

/// A stream that keeps its modules loaded until it ends, fails or is dropped.
struct Leased {
    source: Option<BoxStream<'static, Result<Value>>>,
    lease: Option<Lease>,
}

impl Stream for Leased {
    type Item = Result<Value>;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let Some(source) = self.source.as_mut() else {
            return Poll::Ready(None);
        };
        let item = source.as_mut().poll_next(context);
        if matches!(item, Poll::Ready(None | Some(Err(_)))) {
            self.source = None;
            self.lease = None;
        }
        item
    }
}

impl Services for Registry {
    fn has(&self, id: &str) -> bool {
        !self.registrations(id).is_empty()
    }

    fn signature(&self, id: &str) -> Option<String> {
        let (_, first) = self.registrations(id).into_iter().next()?;
        Some(builtin(id).map_or(first.signature, str::to_owned))
    }

    fn inspect(&self) -> Vec<ModuleServiceView> {
        let layers = (self.current)();
        layers
            .iter()
            .flat_map(|layer| {
                let owner = layer.owner().to_owned();
                layer
                    .registrations()
                    .into_iter()
                    .map(move |r| ModuleServiceView {
                        owner: owner.clone(),
                        service: r.id,
                        mode: r.mode,
                    })
            })
            .collect()
    }

    fn validate(&self, defaults: &[HarnessService]) -> Result<()> {
        let mut contracts: HashMap<String, String> = defaults
            .iter()
            .map(|service| (service.as_str().to_owned(), service.as_str().to_owned()))
            .collect();
        let mut supplied: HashSet<String> = contracts.keys().cloned().collect();
        let layers = (self.current)();
        for layer in &layers {
            for r in layer.registrations() {
                if contracts
                    .get(&r.id)
                    .is_some_and(|signature| *signature != r.signature)
                {
                    return Err(Error::invalid(format!(
                        "Incompatible service contract {}",
                        r.id
                    )));
                }
                if r.mode == ModuleServiceMode::Provide && supplied.contains(&r.id) {
                    return Err(Error::invalid(format!(
                        "Duplicate service {}; use replace explicitly",
                        r.id
                    )));
                }
                if r.mode == ModuleServiceMode::Wrap && !supplied.contains(&r.id) {
                    return Err(Error::invalid(format!("Missing service {}", r.id)));
                }
                supplied.insert(r.id.clone());
                contracts.insert(r.id, r.signature);
            }
        }
        for layer in &layers {
            for (id, signature) in layer.requirements() {
                if contracts.get(&id) != Some(&signature) {
                    return Err(Error::invalid(format!(
                        "Missing or incompatible service {id} required by {}",
                        layer.owner()
                    )));
                }
            }
        }
        Ok(())
    }

    fn invoke(
        &self,
        mut call: ServiceCall,
        fallback: Option<ServiceNext>,
    ) -> BoxFuture<'static, Result<ServiceReply>> {
        // Composed before the first await: a reload changes the next call, never this one.
        let (layers, inherited) = self.layers();
        let active = Arc::new(AtomicBool::new(true));
        let mut lease = Lease {
            holds: Vec::with_capacity(layers.len()),
            active: Arc::clone(&active),
        };
        let composed = (|| {
            for layer in layers.iter() {
                lease.holds.push(layer.acquire(inherited)?);
            }
            let mut handler = fallback;
            let mut expected = builtin(&call.service).map(str::to_owned);
            for layer in layers.iter() {
                for r in layer.registrations() {
                    if r.id != call.service {
                        continue;
                    }
                    if *expected.get_or_insert_with(|| r.signature.clone()) != r.signature {
                        return Err(Error::invalid(format!(
                            "Incompatible service contract {}",
                            r.id
                        )));
                    }
                    handler = Some(layered(layer.owner(), r, handler)?);
                }
            }
            handler.ok_or_else(|| Error::invalid(format!("Missing service {}", call.service)))
        })();
        call.live.services = Some(Arc::new(Registry {
            current: Arc::clone(&self.current),
            pinned: Some(Snapshot { layers, active }),
        }));
        Box::pin(async move {
            let reply = composed?(call).await?;
            Ok(match reply {
                ServiceReply::Stream(source) => ServiceReply::Stream(Box::pin(Leased {
                    source: Some(source),
                    lease: Some(lease),
                })),
                value => {
                    drop(lease);
                    value
                }
            })
        })
    }
}
