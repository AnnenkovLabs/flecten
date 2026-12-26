//! When a session may look a word up.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use fl_base::testing::temp_dir;
use fl_base::{BoxFuture, Result};
use fl_context::dictionary::session_dictionary;
use fl_events::approval::{PermissionAction, PermissionPolicy, PermissionRule};
use fl_policy::{RuleEngine, RuleEngineOptions, WorkspacePolicy, WorkspacePolicyOptions};
use fl_ports::testing::session_options;
use fl_ports::{DictionaryPort, PermissionEngine};
use fl_proto::dictionary::DictionaryRecord;
use serde_json::json;

use crate::support::{Model, registry};

struct Words(AtomicUsize);

impl DictionaryPort for Words {
    fn list(&self) -> BoxFuture<'_, Result<Vec<DictionaryRecord>>> {
        self.0.fetch_add(1, Ordering::SeqCst);
        let glass = json!([{
            "id": "liquid-glass", "term": "Liquid Glass", "aliases": [], "category": "design",
            "definition": "A translucent material.", "sources": [], "source": "public",
        }]);
        Box::pin(async move { Ok(serde_json::from_value(glass).unwrap()) })
    }
}

#[tokio::test]
async fn a_word_is_looked_up_only_while_memory_may_be_read_and_nobody_is_asked() {
    use PermissionPolicy::{Ask, Auto, Deny};
    let dir = temp_dir();
    let words = Arc::new(Words(AtomicUsize::new(0)));
    for (policy, closed, found) in [
        (Deny, false, false),
        (Ask, false, false),
        (Auto, true, false),
        (Auto, false, true),
    ] {
        let mut rule = PermissionRule::new(PermissionAction::Read, policy);
        rule.tool = Some("memory".into());
        let rules = RuleEngineOptions {
            rules: vec![rule],
            ..Default::default()
        };
        let engine = RuleEngine::new(rules, None, None);
        let mut options = session_options(&dir, Model::plain(), registry(Vec::new()));
        options.dictionary = Some(words.clone());
        options.permissions = Some(Arc::new(engine.clone()));
        let denied = if closed {
            vec![".flecten/memory.json".into()]
        } else {
            Vec::new()
        };
        options.boundary.sandbox = Some(Arc::new(WorkspacePolicy::new(WorkspacePolicyOptions {
            workspace_root: dir.to_path_buf(),
            read_deny_prefixes: denied,
            ..Default::default()
        })));
        let mut dictionary = session_dictionary(&options, "Liquid Glass", "s").unwrap();
        let sent = dictionary.delivery(1_000).await;
        assert_eq!(sent.is_some(), found, "{policy:?} {closed}");
        assert_eq!(words.0.load(Ordering::SeqCst), usize::from(found));
        assert!(engine.pending().is_empty());
        if let Some(sent) = sent {
            assert!(sent.content().contains("A translucent material."));
        }
    }
}
