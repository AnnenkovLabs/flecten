//! The GraphQL documents sent to GitHub.

macro_rules! pull_fields {
    () => {
        r#"
  id number title url state isDraft headRefName headRefOid baseRefName
  author { login } reviewDecision mergeable mergeStateStatus additions deletions updatedAt
  repository { nameWithOwner }
  headRepository { nameWithOwner }
"#
    };
}

macro_rules! comment_fields {
    () => {
        r#"
  id author { login __typename } authorAssociation body url createdAt updatedAt
"#
    };
}

macro_rules! check_contexts {
    () => {
        r#"
  contexts(first: 100, after: $cursor) {
    totalCount
    pageInfo { endCursor hasNextPage }
    nodes {
      __typename
      ... on CheckRun {
        id name status conclusion summary detailsUrl url startedAt completedAt
        isRequired(pullRequestNumber: $number)
        checkSuite { workflowRun { url } }
      }
      ... on StatusContext {
        id context state description targetUrl createdAt
        isRequired(pullRequestNumber: $number)
      }
    }
  }
"#
    };
}

macro_rules! summary_fields {
    () => {
        concat!(
            r#"
  "#,
            pull_fields!(),
            r#"
  commits(last: 1) { nodes { commit { statusCheckRollup {
    contexts(first: 1) {
      checkRunCountsByState { count state }
      statusContextCountsByState { count state }
    }
  } } } }
  reviewThreads(last: 100) { totalCount nodes { isResolved } }
"#
        )
    };
}

pub(super) const PULL_DETAIL: &str = concat!(
    r#"
  query PullDetail($owner: String!, $name: String!, $number: Int!, $cursor: String) {
    viewer { login }
    repository(owner: $owner, name: $name) {
      mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed viewerDefaultMergeMethod viewerPermission
      pullRequest(number: $number) {
        "#,
    pull_fields!(),
    r#"
        body autoMergeRequest { enabledAt }
        labels(first: 100) { totalCount nodes { name } }
        reviewRequests(first: 100) {
          totalCount
          nodes { requestedReviewer {
            ... on User { login }
            ... on Mannequin { login }
            ... on Team { slug organization { login } }
            ... on Bot { login }
          } }
        }
        commits(last: 1) { nodes { commit {
          checkSuites(first: 100) { nodes { status workflowRun { url } } }
          statusCheckRollup {
          "#,
    check_contexts!(),
    r#"
        } } } }
        reviewThreads(last: 100) { totalCount nodes {
          id path line isResolved isOutdated
          firstComment: comments(first: 1) { nodes { diffHunk } }
          comments(last: 100) { totalCount nodes { "#,
    comment_fields!(),
    r#" } }
        } }
        reviews(last: 100) { totalCount nodes { "#,
    comment_fields!(),
    r#" state } }
        comments(last: 100) { totalCount nodes { "#,
    comment_fields!(),
    r#" } }
      }
    }
  }
"#
);

pub(super) const PULL_CHECKS: &str = concat!(
    r#"
  query PullChecks($owner: String!, $name: String!, $head: GitObjectID!, $number: Int!, $cursor: String!) {
    repository(owner: $owner, name: $name) {
      object(oid: $head) {
        ... on Commit { statusCheckRollup { "#,
    check_contexts!(),
    r#" } }
      }
    }
  }
"#
);

pub(super) const BRANCH_PULLS: &str = concat!(
    r#"
  query BranchPulls($owner: String!, $name: String!, $branch: String!, $cursor: String, $states: [PullRequestState!]) {
    repository(owner: $owner, name: $name) {
      pullRequests(first: 30, after: $cursor, headRefName: $branch, states: $states, orderBy: {field: UPDATED_AT, direction: DESC}) {
        pageInfo { hasNextPage endCursor }
        nodes { "#,
    summary_fields!(),
    r#" }
      }
    }
  }
"#
);

pub(super) const LIST_PULLS: &str = concat!(
    r#"
  query ListPulls($query: String!, $limit: Int!) {
    search(type: ISSUE, query: $query, first: $limit) {
      nodes { __typename ... on PullRequest { "#,
    summary_fields!(),
    r#" } }
    }
  }
"#
);

pub(super) const REPOSITORY_PARENT: &str = r#"
  query RepositoryParent($owner: String!, $name: String!) {
    repository(owner: $owner, name: $name) { parent { nameWithOwner } }
  }
"#;

pub(super) const REPOSITORY_ID: &str = r#"
  query RepositoryId($owner: String!, $name: String!) {
    repository(owner: $owner, name: $name) { id }
  }
"#;

pub(super) fn mutation(field: &str, kind: &str, select: &str) -> String {
    format!("mutation PullAction($input: {kind}!) {{ {field}(input: $input) {{ {select} }} }}")
}
