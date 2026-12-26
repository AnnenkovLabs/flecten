//! Waking the leading chat, also when its computer left the list.

use super::*;

impl Led {
    /// The computer left the list: each leader is told once, then its chats are forgotten.
    pub(super) async fn removed(&self, entries: Vec<LedEntry>) -> Result<()> {
        // What a leader had stopped or never started is not news for it.
        let ended: HashSet<&str> = entries
            .iter()
            .filter(|entry| entry.end.is_some())
            .map(|entry| entry.chat.as_str())
            .collect();
        let removed = self
            .store
            .remove(|known| ended.contains(known.chat.as_str()))
            .await;
        self.report("removed", removed);
        let mut order: Vec<&str> = Vec::new();
        let mut leaders: HashMap<&str, Vec<&LedEntry>> = HashMap::new();
        for entry in entries.iter().filter(|entry| entry.end.is_none()) {
            let own = leaders.entry(&entry.leader).or_default();
            if own.is_empty() {
                order.push(&entry.leader);
            }
            own.push(entry);
        }
        for leader in order {
            let own = &leaders[leader];
            let Some(last) = own.last() else { continue };
            let computer = last.computer.as_str();
            let notice = fl_base::prompt!("chats/removed.md", trim);
            let mut lines =
                vec![notice.replace("{computer}", &markdown_value(&last.computer_name))];
            lines.extend(
                own.iter().map(|known| {
                    format!("- {} (id: {})", markdown_value(&known.title), known.chat)
                }),
            );
            let ids = own.iter().map(|known| known.chat.clone()).collect();
            if self.wake(computer, last, lines.join("\n"), ids).await? {
                let forgotten = self
                    .store
                    .remove(|known| known.computer == computer && known.leader == leader)
                    .await;
                self.report(computer, forgotten);
            }
        }
        Ok(())
    }

    pub(super) async fn wake(
        &self,
        computer: &str,
        to: &LedEntry,
        prompt: String,
        mut ids: Vec<String>,
    ) -> Result<bool> {
        ids.push(computer.to_owned());
        ids.sort();
        let id = sha256_hex(ids.join("\n").as_bytes());
        let folder = Folder {
            cwd: to.leader_cwd.clone(),
            projectless: to.projectless,
        };
        let command =
            json!({ "type": "chats.wake", "sessionId": to.leader, "prompt": prompt, "id": id });
        // Noted first: the run may end before the answer of this command is read.
        lock(&self.deliveries)
            .waiting
            .insert(to.leader.clone(), computer.to_owned());
        let reply = ask(self.hub.as_ref(), None, &folder, command, WAKE, &self.stop).await?;
        let accepted = reply["accepted"]
            .as_bool()
            .ok_or_else(|| Error::invalid("The reply says nothing about the wake."))?;
        if accepted {
            lock(&self.deliveries).waiting.remove(&to.leader);
        }
        Ok(accepted)
    }
}

impl Led {
    pub(super) async fn news(&self, to: &LedEntry) -> Result<()> {
        let computer = to.computer.as_str();
        // Taken before the question: a chat recorded after it cannot be missing from the answer.
        let own: Vec<LedEntry> = self
            .chats_of(computer)
            .into_iter()
            .filter(|entry| entry.leader == to.leader && entry.cwd == to.cwd && entry.end.is_none())
            .collect();
        let query = json!({ "type": "chats.led.news", "leader": to.leader });
        let mut reply = self.command(computer, &to.cwd, query).await?;
        let news: LedNews = fl_base::json::from_value(reply["news"].take())?;
        for entry in own {
            let chat = entry.chat.as_str();
            let written = match news.states.iter().find(|state| state.chat == chat) {
                Some(there) => {
                    self.store
                        .patch(chat, |known| {
                            known.state.clone_from(&there.state);
                            known.seen = Some(true);
                            if !there.sandbox {
                                known.base = None;
                            }
                        })
                        .await
                }
                None if entry.seen == Some(true) => {
                    self.store.remove(|known| known.chat == chat).await
                }
                None => Ok(()),
            };
            self.report(computer, written);
        }
        let Some(said) = &news.prompt else {
            return Ok(());
        };
        let notice = fl_base::prompt!("chats/away.md", trim);
        let notice = notice.replace("{computer}", &markdown_value(&to.computer_name));
        let prompt = format!("{notice}\n\n{said}");
        let ids = news.chats.iter().map(|chat| chat.news.clone()).collect();
        if !self.wake(computer, to, prompt, ids).await? {
            return Ok(());
        }
        let heard = json!({ "type": "chats.led.heard", "leader": to.leader, "chats": news.chats });
        self.command(computer, &to.cwd, heard).await?;
        Ok(())
    }
}
