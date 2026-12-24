import part0 from "./activity";
import part1 from "./activity-2";
import agentCards from "./agent-cards";
import agentManage from "./agent-manage";
import agentPeers from "./agent-peers";
import agentPlan from "./agent-plan";
import agentProduct from "./agent-product";
import agentSchedule from "./agent-schedule";
import agentSearch from "./agent-search";
import agentWindow from "./agent-window";
import approvals from "./approvals";
import atlas from "./atlas";
import atlasEditor from "./atlas-editor";
import browser from "./browser";
import browserLibrary from "./browser-library";
import chatgpt from "./chatgpt";
import chats from "./chats";
import part2 from "./common";
import part3 from "./common-2";
import part4 from "./common-3";
import part5 from "./common-4";
import compaction from "./compaction";
import part6 from "./composer";
import part7 from "./composer-2";
import computers from "./computers";
import computersSettings from "./computers-settings";
import context from "./context";
import dictionary from "./dictionary";
import dock from "./dock";
import dockChat from "./dock-chat";
import dockPanes from "./dock-panes";
import part17 from "./editor";
import part18 from "./editor-2";
import part19 from "./editor-3";
import flamewake from "./flamewake";
import gitActions from "./git-actions";
import gitPulls from "./git-pulls";
import hooks from "./hooks";
import imageEditor from "./image-editor";
import imageGeneration from "./image-generation";
import imageResults from "./image-results";
import kanban from "./kanban";
import lines from "./lines";
import linesAwareness from "./lines-awareness";
import linesGithub from "./lines-github";
import linesRisks from "./lines-risks";
import linkTags from "./link-tags";
import marketplace from "./marketplace";
import mcp from "./mcp";
import mcpChat from "./mcp-chat";
import messageHistory from "./message-history";
import modelDefaults from "./model-defaults";
import modelPopup from "./model-popup";
import modules from "./modules";
import onboarding from "./onboarding";
import projects from "./projects";
import providerProtection from "./provider-protection";
import part13 from "./providers";
import part14 from "./providers-2";
import part15 from "./providers-3";
import part16 from "./providers-4";
import remote from "./remote";
import review from "./review";
import reviewSetup from "./review-setup";
import server from "./server";
import part8 from "./settings";
import part9 from "./settings-2";
import part10 from "./settings-3";
import part11 from "./settings-4";
import skillMetadata from "./skill-metadata";
import storageMigration from "./storage-migration";
import part12 from "./tasks";
import themeColors from "./theme-colors";
import threadNew from "./thread-new";
import toolDocks from "./tool-docks";
import tools from "./tools";
import twin from "./twin";
import twinCorrection from "./twin-correction";
import vision from "./vision";
import webSearch from "./web-search";
import workerAcceptance from "./worker-acceptance";

export default {
  ...agentSchedule,
  ...agentSearch,
  ...agentManage,
  ...agentPeers,
  ...agentPlan,
  ...agentProduct,
  ...agentCards,
  ...chats,
  ...chatgpt,
  ...gitPulls,
  ...linkTags,
  ...gitActions,
  ...atlas,
  ...browser,
  ...browserLibrary,
  ...atlasEditor,
  ...lines,
  ...linesGithub,
  ...linesRisks,
  ...linesAwareness,
  ...remote,
  ...server,
  ...dock,
  ...dockChat,
  ...dockPanes,
  ...flamewake,
  ...onboarding,
  ...themeColors,
  ...threadNew,
  ...providerProtection,
  ...storageMigration,
  ...skillMetadata,
  ...workerAcceptance,
  ...projects,
  ...twin,
  ...twinCorrection,
  ...dictionary,
  ...approvals,
  ...hooks,
  ...imageEditor,
  ...kanban,
  ...review,
  ...reviewSetup,
  ...vision,
  ...webSearch,
  ...imageGeneration,
  ...imageResults,
  ...modelDefaults,
  ...modelPopup,
  ...modules,
  ...marketplace,
  ...mcp,
  ...mcpChat,
  ...messageHistory,
  ...toolDocks,
  ...tools,
  ...computers,
  ...computersSettings,
  ...context,
  ...compaction,
  ...part0,
  ...part1,
  ...part2,
  ...part3,
  ...part4,
  ...part5,
  ...part6,
  ...part7,
  ...part8,
  ...part9,
  ...part10,
  ...part11,
  ...part12,
  ...part13,
  ...part14,
  ...part15,
  ...part16,
  ...part17,
  ...part18,
  ...part19,
  ...agentWindow,
} as const;
