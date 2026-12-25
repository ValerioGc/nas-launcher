import type { Component } from 'vue';

export interface AppSection {
  id: string;
  label: string;
  icon?: string;
  component: Component;
}
