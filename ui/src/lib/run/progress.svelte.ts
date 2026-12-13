import {
  isTaskProgressSettled,
  projectTaskProgress,
  type TaskProgress,
} from "../../../../shared/task-progress";

/** Owned by TaskView. Keep presentation state across Agent / IDE switches. */
export class ProgressView {
  #last: TaskProgress | undefined;
  #floor = 0;
  current = $state.raw<TaskProgress | undefined>();

  reset(): void {
    this.current = this.#last = undefined;
    this.#floor = 0;
  }

  apply(next: TaskProgress, restoring: boolean): void {
    const previous = this.#last;
    if (previous?.taskId === next.taskId) {
      if (next.revision <= previous.revision) return;
    } else {
      if (previous && next.startedAt < previous.startedAt) return;
      this.#floor = 0;
    }
    this.#last = next;
    this.current = restoring && isTaskProgressSettled(next) ? undefined : next;
  }

  dismiss(snapshot = this.current): void {
    if (snapshot && snapshot === this.current && isTaskProgressSettled(snapshot))
      this.current = undefined;
  }

  project(snapshot: TaskProgress, now: number) {
    const view = projectTaskProgress(snapshot, now);
    // Delayed waits and clock adjustments can arrive behind the last painted frame.
    if (snapshot !== this.#last) return view;
    this.#floor = Math.max(this.#floor, view.value);
    return {
      ...view,
      value: this.#floor,
      percent: Math.floor(this.#floor * 100 + 1e-6),
    };
  }
}
