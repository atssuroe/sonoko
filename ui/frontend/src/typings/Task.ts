import ModelBase from 'App/ModelBase';

interface Task extends ModelBase {
  name: string;
  taskName: string;
  interval: number;
  lastExecution: string;
  lastStartTime: string;
  // Sonoko: null when the task is switched off (it keeps its interval).
  nextExecution: string | null;
  enabled?: boolean;
  // Sonoko: whether the task can be switched off.
  canDisable?: boolean;
  lastDuration: string;
}

export default Task;
