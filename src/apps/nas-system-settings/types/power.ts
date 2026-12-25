export interface PowerRule {
  day: string;
  time: string;
  action: string;
  active: boolean;
}

export interface PowerSettings {
  enabled: boolean;
  rules: PowerRule[];
  screenOffMinutes: number;
}
