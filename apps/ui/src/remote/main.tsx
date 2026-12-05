// Phone remote entry (remote.html), served by the desktop app's remote server (apps/desktop/src/remote).
import '@mantine/core/styles.css';
import './styles/remote-global.css';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { MantineProvider } from '@mantine/core';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { setBackend } from '../api/ipc';
import { setRemoteImages } from '../lib/dlimg';
import { cssVariablesResolver, theme } from '../theme';
import { checkSession, remoteBackend, watchVisibility } from './connection';
import { RemoteApp } from './RemoteApp';

setBackend(remoteBackend);
setRemoteImages();
watchVisibility();
void checkSession();

const client = new QueryClient({ defaultOptions: { queries: { staleTime: 30_000, retry: 1, refetchOnWindowFocus: false } } });

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <MantineProvider theme={theme} cssVariablesResolver={cssVariablesResolver} defaultColorScheme="dark">
      <QueryClientProvider client={client}>
        <RemoteApp />
      </QueryClientProvider>
    </MantineProvider>
  </StrictMode>,
);
