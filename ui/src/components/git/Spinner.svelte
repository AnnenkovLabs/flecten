<span class="git-spinner" aria-hidden="true"></span>

<style>
  .git-spinner {
    width: 12px;
    height: 12px;
    flex: none;
    border: 1.5px solid var(--line-strong);
    border-top-color: var(--text);
    border-radius: 50%;
    animation: git-spin 0.8s linear infinite;
  }

  @keyframes git-spin {
    to {
      transform: rotate(360deg);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .git-spinner {
      animation: none;
    }
  }
</style>
