'use client';

import { createContext, type ReactNode, useContext, useEffect, useMemo, useState } from 'react';

import { useSession } from './session-context';

export interface DomainEnvelope {
  event: {
    data: unknown;
    type: string;
  };
  event_id: string | null;
  id: string;
  occurred_at: string;
  schema_version: number;
}

interface RealtimeContextValue {
  isConnected: boolean;
  latest: DomainEnvelope | null;
  status: RealtimeStatus;
}

export type RealtimeStatus = 'disabled' | 'connecting' | 'connected' | 'reconnecting' | 'offline';

const RealtimeContext = createContext<RealtimeContextValue | null>(null);

interface RealtimeProviderProps {
  children: ReactNode;
}

function isDomainEnvelope(value: unknown): value is DomainEnvelope {
  if (!value || typeof value !== 'object') {
    return false;
  }

  const candidate = value as Partial<DomainEnvelope>;

  return (
    (candidate.event_id === null || typeof candidate.event_id === 'string') &&
    typeof candidate.id === 'string' &&
    typeof candidate.occurred_at === 'string' &&
    typeof candidate.schema_version === 'number' &&
    typeof candidate.event?.type === 'string'
  );
}

export function RealtimeProvider({ children }: RealtimeProviderProps) {
  const { isAuthenticated } = useSession();
  const [latest, setLatest] = useState<DomainEnvelope | null>(null);
  const [status, setStatus] = useState<RealtimeStatus>(isAuthenticated ? 'connecting' : 'disabled');

  useEffect(() => {
    if (!isAuthenticated) {
      return;
    }

    let stopped = false;
    let socket: WebSocket | null = null;
    let stream: EventSource | null = null;
    let reconnectTimer: number | null = null;
    let handshakeTimer: number | null = null;
    let keepaliveTimer: number | null = null;
    let reconnectAttempt = 0;
    let hasConnected = false;

    const closeTransport = () => {
      if (handshakeTimer !== null) {
        window.clearTimeout(handshakeTimer);
        handshakeTimer = null;
      }

      if (keepaliveTimer !== null) {
        window.clearInterval(keepaliveTimer);
        keepaliveTimer = null;
      }

      const previousSocket = socket;
      const previousStream = stream;
      socket = null;
      stream = null;
      previousSocket?.close();
      previousStream?.close();
    };

    const disconnect = () => {
      if (reconnectTimer !== null) {
        window.clearTimeout(reconnectTimer);
        reconnectTimer = null;
      }

      closeTransport();
    };

    const scheduleReconnect = () => {
      if (stopped || !navigator.onLine || reconnectTimer !== null) {
        return;
      }

      reconnectAttempt += 1;
      const delay = Math.min(1_000 * 2 ** Math.min(reconnectAttempt - 1, 4), 15_000);
      reconnectTimer = window.setTimeout(() => {
        reconnectTimer = null;
        connect();
      }, delay);
    };

    function receiveMessage(message: MessageEvent) {
      try {
        const parsed: unknown = JSON.parse(String(message.data));

        if (isDomainEnvelope(parsed)) {
          setLatest(parsed);
        }
      } catch {
        // Preserve the last valid event across malformed transport messages.
      }
    }

    function connected() {
      hasConnected = true;
      reconnectAttempt = 0;
      setStatus('connected');
    }

    function disconnected() {
      closeTransport();
      setStatus(navigator.onLine ? 'reconnecting' : 'offline');
      scheduleReconnect();
    }

    function connectStream() {
      if (!navigator.onLine || typeof EventSource === 'undefined') {
        disconnected();
        return;
      }

      closeTransport();
      const connection = new EventSource('/api/v1/realtime/sse?format=message');
      stream = connection;
      connection.addEventListener('open', () => {
        if (stream !== connection) return;
        connected();
      });
      connection.addEventListener('message', (message) => {
        if (stream !== connection) return;
        receiveMessage(message);
      });
      connection.addEventListener('error', () => {
        if (stream !== connection) return;
        disconnected();
      });
    }

    function connect() {
      if (stopped) {
        return;
      }

      if (!navigator.onLine) {
        setStatus('offline');
        return;
      }

      setStatus(hasConnected ? 'reconnecting' : 'connecting');
      const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
      let connection: WebSocket;
      try {
        connection = new WebSocket(`${protocol}//${window.location.host}/api/v1/realtime/ws`);
      } catch {
        connectStream();
        return;
      }
      socket = connection;
      let opened = false;
      handshakeTimer = window.setTimeout(connectStream, 5_000);

      connection.addEventListener('open', () => {
        if (socket !== connection) return;
        if (handshakeTimer !== null) {
          window.clearTimeout(handshakeTimer);
          handshakeTimer = null;
        }
        opened = true;
        connected();
        keepaliveTimer = window.setInterval(() => {
          if (connection.readyState === WebSocket.OPEN) {
            connection.send('{"type":"keepalive"}');
          }
        }, 20_000);
      });

      connection.addEventListener('message', (message) => {
        if (socket !== connection) return;
        receiveMessage(message);
      });

      const handleSocketFailure = () => {
        if (socket !== connection) return;
        if (opened) {
          disconnected();
        } else {
          connectStream();
        }
      };

      connection.addEventListener('close', handleSocketFailure);
      connection.addEventListener('error', handleSocketFailure);
    }

    const handleOffline = () => {
      disconnect();
      setStatus('offline');
    };

    const handleOnline = () => {
      disconnect();
      connect();
    };

    connect();
    window.addEventListener('offline', handleOffline);
    window.addEventListener('online', handleOnline);

    return () => {
      stopped = true;
      disconnect();
      window.removeEventListener('offline', handleOffline);
      window.removeEventListener('online', handleOnline);
    };
  }, [isAuthenticated]);

  const value = useMemo<RealtimeContextValue>(
    () => ({
      isConnected: isAuthenticated && status === 'connected',
      latest: isAuthenticated ? latest : null,
      status: isAuthenticated ? status : 'disabled'
    }),
    [isAuthenticated, latest, status]
  );

  return <RealtimeContext.Provider value={value}>{children}</RealtimeContext.Provider>;
}

export function useRealtime(): RealtimeContextValue {
  const value = useContext(RealtimeContext);

  if (!value) {
    throw new Error('useRealtime must be used within RealtimeProvider.');
  }

  return value;
}
