//! Lines the person can start from.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use fl_atlas::split_page;
use fl_base::json::JsonObject;
use fl_base::{Error, Result, prompt, time};
use fl_proto_services::lines::{LinesLine, LinesLineCreate, LinesLineTemplate, LinesWhen};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::line::Line;
use crate::lock;

/// A watch that comes with a template.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct TemplateWatch {
    title: String,
    when: LinesWhen,
    instruction: String,
    news: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct Template {
    #[serde(flatten)]
    pub view: LinesLineTemplate,
    pub watches: Vec<TemplateWatch>,
}

/// The templates in the order the window shows them.
pub(crate) fn templates() -> Result<&'static [Template]> {
    static READ: OnceLock<Vec<Template>> = OnceLock::new();
    if let Some(templates) = READ.get() {
        return Ok(templates);
    }
    let templates = read_templates()?;
    Ok(READ.get_or_init(|| templates))
}

fn read_templates() -> Result<Vec<Template>> {
    #[derive(Deserialize)]
    struct Fields {
        name: String,
        #[serde(default)]
        shape: fl_proto_services::lines::LinesShape,
        watches: Vec<TemplateWatch>,
    }
    let pages = [
        ("github", prompt!("lines/templates/github.md")),
        ("business", prompt!("lines/templates/business.md")),
        ("personal", prompt!("lines/templates/personal.md")),
    ];
    let read = pages.iter().map(|(id, text)| {
        let page = split_page(text)?;
        let fields: Fields = fl_base::json::read(Value::Object(page.fields))
            .map_err(|error| Error::invalid(format!("Template {id}: {error}")))?;
        let view = LinesLineTemplate {
            id: (*id).to_owned(),
            name: fields.name,
            shape: fields.shape,
            role: page.body.trim().to_owned(),
        };
        Ok(Template {
            view,
            watches: fields.watches,
        })
    });
    read.collect()
}

/// A new line as the person asked for it, with `id` made from its name.
pub(crate) struct Creation {
    pub line: LinesLineCreate,
    pub template: Option<Template>,
}

impl Creation {
    /// Reads what the window sent; fields it left out come from the template.
    pub fn parse(raw: Value) -> Result<Self> {
        let Value::Object(mut fields) = raw else {
            return Err(Error::invalid("A line is an object."));
        };
        let template = match fields.shift_remove("template") {
            Some(Value::String(id)) if !id.is_empty() => {
                let known = templates()?.iter().find(|t| t.view.id == id);
                let known = known.ok_or_else(|| Error::invalid("Unknown template."))?;
                Some(known.clone())
            }
            None | Some(Value::String(_)) => None,
            Some(_) => return Err(Error::invalid("Unknown template.")),
        };
        if let Some(template) = &template {
            let given = |fields: &JsonObject, key| fields.contains_key(key);
            if !given(&fields, "shape") {
                fields.insert("shape".into(), json!(template.view.shape));
            }
            if !given(&fields, "role") {
                fields.insert("role".into(), json!(template.view.role));
            }
        }
        Ok(Self {
            line: LinesLineCreate::parse(Value::Object(fields))?,
            template,
        })
    }

    /// The settings of the new line. One from the GitHub template works on GitHub from the start.
    pub fn config(&self, id: String) -> Result<LinesLine> {
        let mut config = json!(self.line);
        config["id"] = id.into();
        config["createdAt"] = time::now_iso().into();
        if self
            .template
            .as_ref()
            .is_some_and(|t| t.view.id == "github")
        {
            config["template"] = "github".into();
            config["github"] = true.into();
        }
        Ok(LinesLine::parse(config)?)
    }
}

/// Adds the watches of a template to a new line.
pub(crate) async fn install(line: &Arc<Line>, template: &Template) -> Result<()> {
    let projects = match &lock(&line.book).line.projects {
        Some(projects) => {
            let names = projects.iter().map(|path| {
                let name = Path::new(path).file_name();
                name.map_or_else(|| path.clone(), |name| name.to_string_lossy().into_owned())
            });
            names.collect::<Vec<_>>().join(", ")
        }
        None => "all projects".to_owned(),
    };
    for watch in &template.watches {
        line.save_watch(json!({
            "title": watch.title,
            "when": watch.when,
            "instruction": format!("Projects: {projects}. {}", watch.instruction),
            "news": watch.news,
        }))
        .await?;
    }
    Ok(())
}

/// The full templates, with their watches, as `lines.state` answers them.
pub fn line_templates() -> Vec<Value> {
    let listed = templates().unwrap_or_default();
    listed.iter().map(|template| json!(template)).collect()
}
