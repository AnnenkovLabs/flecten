//! The runtimes and requests of folders on added computers.

use super::*;

impl Computers {
    /// The spawner of the runtimes of the folders of one added computer.
    pub fn spawner(&self, location: &str) -> Result<RuntimeSpawner> {
        let connection = self.connection(location)?;
        let this = self.this.clone();
        let location = location.to_owned();
        Ok(Arc::new(
            move |cwd: &str, projectless: bool, handlers: Arc<dyn RuntimeHandlers>| {
                let runtime = computer_runtime(Arc::clone(&connection), cwd, projectless, handlers);
                if let Some(computers) = this.upgrade() {
                    let id = workspace_id(&format!("{location}:{cwd}"));
                    let mut runtimes = lock(&computers.runtimes);
                    runtimes.retain(|(known, _)| *known != id);
                    runtimes.push((id, Arc::clone(&runtime)));
                }
                Ok(runtime as Arc<dyn RuntimeProcess>)
            },
        ))
    }
}

impl ComputerRoutes for Computers {
    fn proxy(
        &self,
        workspace: &Arc<Workspace>,
        request: Request,
        rest: &str,
    ) -> BoxFuture<'static, Result<Response>> {
        let connection = match workspace.location() {
            Some(ProjectLocation::Computer(id)) => self.hub.connection(id),
            _ => None,
        };
        let Some(connection) = connection else {
            return Box::pin(std::future::ready(Err(not_found())));
        };
        let peer = lock(&self.runtimes)
            .iter()
            .find(|(id, _)| id == workspace.id())
            .and_then(|(_, runtime)| runtime.peer_id());
        let folder = ProxiedFolder {
            cwd: workspace.cwd().to_owned(),
            projectless: workspace.projectless(),
            peer,
        };
        proxy_peer(
            connection,
            folder,
            request,
            rest.to_owned(),
            self.stop.clone(),
        )
    }

    fn led(&self, input: Value) -> BoxFuture<'static, Result<JsonObject>> {
        self.led.handle(input)
    }
}
