export interface NetworkConnection {
  kind: 'lan' | 'wifi';
  connected: boolean;
  interface: string;
  ssid: string | null;
  signal: number | null;
  security: string | null;
  ipv4: string;
  netmask: string;
  gateway: string;
  dns: string[];
  mac: string;
  speed: string | null;
}

export interface WifiNetwork {
  ssid: string;
  signal: number;
  security: string;
  known: boolean;
}

export interface NetworkAdapter {
  interface: string;
  kind: 'lan' | 'wifi';
  state: 'connected' | 'disconnected' | 'unavailable' | 'unmanaged';
  enabled: boolean;
  inUse: boolean;
  canToggle: boolean;
}

export interface NetworkState {
  connection: NetworkConnection;
  wifi: WifiNetwork[];
  wiredAvailable: boolean;
  wiredConnected: boolean;
  adapters: NetworkAdapter[];
  canConnect: boolean;
  canDisconnect: boolean;
  wifiProblem: WifiProblem | null;
}

export type WifiProblem = 'noNetworkManager' | 'noDevice' | 'listFailed' | 'disabled';
