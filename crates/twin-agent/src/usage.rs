//! What the requests of one job cost.

use std::collections::HashSet;

use fl_events::Usage;
use fl_events::provider::{ProviderResponse, ReportedUsage};
use fl_proto_services::twin::{TwinCharge, TwinUsage};

use crate::target::TwinTarget;

/// The usage of a job that sent no request.
pub(crate) fn nothing_spent() -> TwinUsage {
    TwinUsage {
        requested: Some(false),
        ..TwinUsage::default()
    }
}

/// Counts every request at its own price, and the requests whose usage nobody reported.
#[derive(Debug, Default)]
pub(crate) struct Spending {
    charges: Vec<TwinCharge>,
    missing: u64,
    receipts: HashSet<String>,
    /// A request was sent and nothing was reported about it yet.
    is_open: bool,
}

impl Spending {
    /// A request goes out. One that breaks off without a word can still be billed.
    pub fn start(&mut self) {
        self.missing += u64::from(self.is_open);
        self.is_open = true;
    }

    /// The service refused the request before any work.
    pub fn refused(&mut self) {
        self.is_open = false;
    }

    /// Takes a reported usage; without a name it is that of the target.
    pub fn charge(
        &mut self,
        target: &TwinTarget,
        provider: Option<&str>,
        model: Option<&str>,
        usage: &Usage,
    ) {
        self.is_open = false;
        let provider = provider.unwrap_or(&target.model.provider_id);
        let model = model.unwrap_or(&target.model.model);
        self.charges.push(TwinCharge {
            input: usage.input as f64,
            output: usage.output as f64,
            cached: usage.cached as f64,
            cost_usd: target.cost(provider, model, usage),
        });
    }

    /// Takes the record of one request; the same record can come twice.
    pub fn receipt(&mut self, response: &ProviderResponse) {
        self.is_open = false;
        let id = response
            .attempt_id
            .as_ref()
            .or(response.request_id.as_ref());
        let id = id.map_or("unidentified", String::as_str);
        if !self.receipts.insert(id.to_owned()) {
            return;
        }
        if response.usage == ReportedUsage::Missing && response.requested != Some(false) {
            self.missing += 1;
        }
    }

    /// Counts a request that reported nothing.
    pub fn unreported(&mut self) {
        self.missing += 1;
    }

    pub fn view(&self) -> TwinUsage {
        let missing = self.missing + u64::from(self.is_open);
        if self.charges.is_empty() && missing == 0 {
            return nothing_spent();
        }
        let total = |of: fn(&TwinCharge) -> f64| self.charges.iter().map(of).sum();
        let cost: Option<f64> = self.charges.iter().map(|charge| charge.cost_usd).sum();
        TwinUsage {
            input: total(|charge| charge.input),
            output: total(|charge| charge.output),
            cached: total(|charge| charge.cached),
            // A sum with a gap in it would look like the whole price.
            cost_usd: cost.filter(|_| missing == 0 && !self.charges.is_empty()),
            requested: None,
            charges: Some(self.charges.clone()),
            missing_requests: Some(missing),
        }
    }
}

/// The usage of two jobs together.
pub(crate) fn together(left: TwinUsage, right: TwinUsage) -> TwinUsage {
    if left.requested == Some(false) {
        return right;
    }
    if right.requested == Some(false) {
        return left;
    }
    let missing = left.missing_requests.unwrap_or(0) + right.missing_requests.unwrap_or(0);
    let charges = left.charges.into_iter().chain(right.charges);
    TwinUsage {
        input: left.input + right.input,
        output: left.output + right.output,
        cached: left.cached + right.cached,
        cost_usd: left
            .cost_usd
            .zip(right.cost_usd)
            .map(|(left, right)| left + right),
        requested: None,
        charges: Some(charges.flatten().collect()),
        missing_requests: Some(missing),
    }
}
