import type { LinesInboxItem } from "../../../../shared/lines";
import { t } from "../i18n.svelte";

/** The core names a risk in the words of the command; the person reads what it does to their work. */
function meaning(label: string) {
  switch (label) {
    case "Delete files":
    case "Recursive delete":
    case "Delete matched files":
      return t("Deletes files");
    case "Delete untracked files":
    case "Delete ignored files":
      return t("Deletes files that Git does not keep");
    case "Hard reset working tree and HEAD":
      return t("Discards changes that are not committed");
    case "Force-push remote history":
      return t("Overwrites the history on the server");
    case "Merge pull request":
      return t("Merges a pull request");
    case "Force-delete branch":
      return t("Deletes a branch, even with unmerged work");
    case "Drop stash entry":
    case "Clear all stashes":
      return t("Deletes changes set aside in Git");
    case "Rewrite Git history":
      return t("Rewrites the Git history");
    case "Expire reflog":
      return t("Deletes the record Git uses to recover lost work");
    case "Raw disk write":
    case "Write to device":
      return t("Writes straight to a disk and can erase it");
    case "Delete containers or volumes":
      return t("Deletes containers or their data");
    case "Delete cluster resources":
    case "Uninstall Helm release":
    case "Destroy infrastructure":
      return t("Removes services that may be running");
    case "Publish package":
      return t("Publishes a package for everyone");
    case "Unpublish package":
      return t("Removes a published package");
    case "Delete repository":
      return t("Deletes a whole repository");
    case "Delete release":
      return t("Deletes a release");
    case "Delete S3 objects":
    case "Remove S3 bucket":
      return t("Deletes files in the cloud");
    case "Clear crontab":
      return t("Deletes all scheduled commands");
    case "Shut down or reboot system":
      return t("Shuts down or restarts the computer");
    case "Delete schedule":
      return t("Deletes a scheduled run");
    case "Install module":
      return t("Installs a module");
    case "Switch to a more expensive model":
      return t("Switches to a more expensive model");
    case "Discard work":
      return t("Throws away work that was not applied");
    case "Run in your terminal":
      return t("Runs in your own terminal");
    default:
      return label;
  }
}

/** The risks of a request as one line, each consequence once. */
export function riskLine(risks: LinesInboxItem["risks"]) {
  const labels = (risks ?? []).flatMap((risk) => (risk.label ? [meaning(risk.label)] : []));
  return [...new Set(labels)].join(" · ");
}
