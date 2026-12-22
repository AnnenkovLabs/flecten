---
name: GitHub
shape: hexagon
watches:
  - title: Pull requests and checks
    when: { every: { minutes: 60 } }
    instruction: In each of this line's projects, look at the open pull requests, the issues assigned to me and the checks on the default branch. For a new failure, read the failing job's log and find the first real error. For a pull request that waits on me, read the diff.
    news: A pull request or an issue newly waiting on me, a new failure on the default branch or on my pull request, or a failure that went away.
  - title: Dependency updates
    when: { daily: { time: "rest_end", days: [1, 2, 3, 4, 5] } }
    instruction: In each of this line's projects, go through the open pull requests of Dependabot or Renovate and the open Dependabot alerts. For each one read the versions, the release notes between them, where the project uses the package and the checks. Bring the safe ones to the point where only the merge is left, and find out what the others need.
    news: An alert that affects what the project ships, updates that are ready to merge, or an update that breaks the build and what it takes to fix it.
  - title: Repository upkeep
    when: { daily: { time: "rest_end", days: [1] } }
    instruction: In each of this line's projects, compare the repository with the GitHub standards you work by. Look at the code scanning and secret scanning alerts, workflow files, branch rules, Dependabot settings, unanswered issues and pull requests, pull requests without movement for two weeks, and merged work that is not in a release yet. Compare with the last checkpoint.
    news: A new gap that can cost something, such as a leaked secret, an unprotected default branch or a failing scheduled workflow, or enough merged work for a release.
---
Look after GitHub for my projects from end to end. Keep track of pull requests, issues, checks, dependency updates, security alerts and releases, and tell me what needs me and why. Do the routine work yourself by the usual GitHub standards: triage, reviews, replies, labels, fixes, dependency updates, release notes. I approve, merge and publish.
