use fl_proto_services::flamewake::FlamewakeTell;
use indexmap::IndexMap;

const TALK: usize = 300;

/// What a page that opens later is told: the latest of each kind and the recent talk.
#[derive(Default)]
pub(crate) struct History {
    latest: IndexMap<String, FlamewakeTell>,
    talk: Vec<FlamewakeTell>,
}

impl History {
    pub fn remember(&mut self, tell: &FlamewakeTell) {
        use FlamewakeTell as T;
        match tell {
            T::Hello { .. } => self.keep("hello", tell),
            T::State { .. } => self.keep("state", tell),
            T::Notes { .. } => self.keep("notes", tell),
            T::Spent { .. } => self.keep("spent", tell),
            T::Check { what, .. } => {
                let what = what.as_str().to_owned();
                self.latest.insert(what, tell.clone());
            }
            T::Fuse { left, .. } if *left > 0.0 => self.keep("fuse", tell),
            T::Fuse { .. } => {
                self.latest.shift_remove("fuse");
            }
            T::Act { said, id, .. } => {
                let same = |row: &&mut T| matches!(&**row, T::Act { said: s, id: i, .. } if s == said && i == id);
                match self.talk.iter_mut().find(same) {
                    Some(row) => *row = tell.clone(),
                    None => self.say(tell),
                }
            }
            T::Said { .. } | T::Answer { .. } => self.say(tell),
            _ => {}
        }
    }

    fn keep(&mut self, kind: &str, tell: &FlamewakeTell) {
        self.latest.insert(kind.to_owned(), tell.clone());
    }

    fn say(&mut self, tell: &FlamewakeTell) {
        self.talk.push(tell.clone());
        if self.talk.len() > TALK {
            self.talk.remove(0);
        }
    }

    pub fn state(&self) -> Option<&FlamewakeTell> {
        self.latest.get("state")
    }

    pub fn clear_talk(&mut self) {
        self.talk.clear();
    }

    pub fn list(&self) -> Vec<FlamewakeTell> {
        self.latest.values().chain(&self.talk).cloned().collect()
    }
}
