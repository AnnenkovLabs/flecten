import { z } from "zod";
import { ComputerProjectSchema } from "../../shared/computers";
import { savedProjectList, withLinkedProjects } from "../app/project-list";
import type { LinkClient } from "../server/link-client";

const Listed = z.object({ projects: z.array(z.record(z.string(), z.unknown())) });

/** This computer's own `projects.list`, as a runtime here would answer it. */
export function localProjects(profile: string, link: LinkClient | undefined, lines: boolean) {
  return async () => {
    let server: Parameters<typeof withLinkedProjects>[1];
    if (link?.linked) {
      if (link.online)
        await link
          .forward({ type: "projects.list" })
          .then((value) => {
            link.projects = Listed.parse(value).projects;
          })
          .catch(() => undefined);
      server = { online: link.online, projects: link.projects };
    }
    const local = await savedProjectList(profile, { linesEnabled: lines && !server });
    return withLinkedProjects<unknown>(local, server);
  };
}

/** The folders of this computer as a computer that added it sees them. */
export function peerProjects(profile: string, server: boolean) {
  return async () => {
    const listed = await savedProjectList(profile, { linesEnabled: false });
    // Folders of a linked server are the server's to offer, unless this daemon is that server.
    const own = listed.filter(
      (project) => server || !("location" in project && project.location === "server"),
    );
    // Whatever the folder is to this computer, to the other one it lives here.
    const shared = own.map((project) => ({ ...project, location: undefined }));
    return ComputerProjectSchema.array().parse(shared);
  };
}
