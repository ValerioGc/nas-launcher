/** Only `running` and `paused` accept requests. */
export type TaskState = 'running' | 'paused' | 'done' | 'failed' | 'cancelled';

/**
 * `progress` is `null` when it is unknown, `pausable` and `cancellable` say what the owner accepts.
 */
export interface UserTask {
  id: string;
  source: string;
  name: string;
  detail: string;
  progress: number | null;
  state: TaskState;
  pausable: boolean;
  cancellable: boolean;
  createdAt: number;
  updatedAt: number;
}
