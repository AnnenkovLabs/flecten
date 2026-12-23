const pullFields = `
  id number title url state isDraft headRefName headRefOid baseRefName
  author { login } reviewDecision mergeable mergeStateStatus additions deletions updatedAt
  repository { nameWithOwner }
  headRepository { nameWithOwner }
`;
const commentFields = `
  id author { login __typename } authorAssociation body url createdAt updatedAt
`;

const checkContexts = `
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
`;

export const PULL_DETAIL = `
  query PullDetail($owner: String!, $name: String!, $number: Int!, $cursor: String) {
    viewer { login }
    repository(owner: $owner, name: $name) {
      mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed viewerDefaultMergeMethod viewerPermission
      pullRequest(number: $number) {
        ${pullFields}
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
        commits(last: 1) { nodes { commit { statusCheckRollup {
          ${checkContexts}
        } } } }
        reviewThreads(last: 100) { totalCount nodes {
          id path line isResolved isOutdated
          firstComment: comments(first: 1) { nodes { diffHunk } }
          comments(last: 100) { totalCount nodes { ${commentFields} } }
        } }
        reviews(last: 100) { totalCount nodes { ${commentFields} state } }
        comments(last: 100) { totalCount nodes { ${commentFields} } }
      }
    }
  }
`;

export const PULL_CHECKS = `
  query PullChecks($owner: String!, $name: String!, $head: GitObjectID!, $number: Int!, $cursor: String!) {
    repository(owner: $owner, name: $name) {
      object(oid: $head) {
        ... on Commit { statusCheckRollup { ${checkContexts} } }
      }
    }
  }
`;

const summaryFields = `
  ${pullFields}
  commits(last: 1) { nodes { commit { statusCheckRollup {
    contexts(first: 1) {
      checkRunCountsByState { count state }
      statusContextCountsByState { count state }
    }
  } } } }
  reviewThreads(last: 100) { totalCount nodes { isResolved } }
`;

export const BRANCH_PULLS = `
  query BranchPulls($owner: String!, $name: String!, $branch: String!, $cursor: String, $states: [PullRequestState!]) {
    repository(owner: $owner, name: $name) {
      pullRequests(first: 30, after: $cursor, headRefName: $branch, states: $states, orderBy: {field: UPDATED_AT, direction: DESC}) {
        pageInfo { hasNextPage endCursor }
        nodes { ${summaryFields} }
      }
    }
  }
`;

export const LIST_PULLS = `
  query ListPulls($query: String!, $limit: Int!) {
    search(type: ISSUE, query: $query, first: $limit) {
      nodes { __typename ... on PullRequest { ${summaryFields} } }
    }
  }
`;

export const REPOSITORY_ID = `
  query RepositoryId($owner: String!, $name: String!) {
    repository(owner: $owner, name: $name) { id }
  }
`;

export function mutation(field: string, type: string, select: string) {
  return `mutation PullAction($input: ${type}!) { ${field}(input: $input) { ${select} } }`;
}
