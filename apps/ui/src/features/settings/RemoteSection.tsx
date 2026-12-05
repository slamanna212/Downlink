import { useEffect, useState } from 'react';
import { Switch, TextInput } from '@mantine/core';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { IconCheck, IconCopy, IconDeviceMobile, IconRefresh, IconShieldCheck, IconShieldExclamation } from '@tabler/icons-react';
import { invoke } from '../../api/ipc';
import type { FirewallStatus, RemoteDevice, RemoteStatus } from '../../api/types';
import { DLButton } from '../../components/DLButton/DLButton';
import { DLIconButton } from '../../components/DLIconButton/DLIconButton';
import { Icon } from '../../components/Icon/Icon';
import { notifyError, notifyInfo } from '../../components/Notify/notify';
import { SettingRow } from '../../components/SettingRow/SettingRow';
import { t } from '../../lib/i18n';
import { formatUpdated } from '../../lib/time';
import { Section } from './Section';
import classes from './Remote.module.css';

import { REMOTE_STATUS_KEY } from '../remote/keys';
const FIREWALL_KEY = ['remote', 'firewall'] as const;

function useRemoteStatus() {
  return useQuery({ queryKey: REMOTE_STATUS_KEY, queryFn: () => invoke('remote_status', {}) });
}

/** Mutations answer with the new status; it replaces the cached one. */
function useRemoteMutation<A>(run: (a: A) => Promise<RemoteStatus>) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: run,
    onSuccess: (s) => {
      qc.setQueryData(REMOTE_STATUS_KEY, s);
      void qc.invalidateQueries({ queryKey: FIREWALL_KEY });
    },
    onError: notifyError,
  });
}

function PortRow({ port, onSave, busy }: { port: number; onSave: (p: number) => void; busy: boolean }) {
  const [value, setValue] = useState(String(port));
  const [error, setError] = useState<string | null>(null);
  const commit = () => {
    const n = Number(value);
    if (!Number.isInteger(n) || n < 1024 || n > 65535) {
      setError(t('remote.port.invalid'));
      return;
    }
    setError(null);
    if (n !== port) onSave(n);
  };
  return (
    <SettingRow label={t('remote.port')} help={t('remote.port.help')}>
      <TextInput
        aria-label={t('remote.port')}
        classNames={{ input: classes.mono }}
        inputMode="numeric"
        value={value}
        error={error}
        disabled={busy}
        onChange={(e) => setValue(e.currentTarget.value.replace(/[^0-9]/g, '').slice(0, 5))}
        onBlur={commit}
        onKeyDown={(e) => e.key === 'Enter' && commit()}
      />
    </SettingRow>
  );
}

function PairCard({ status, onNewCode, renewing }: { status: RemoteStatus; onNewCode: () => void; renewing: boolean }) {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const id = setTimeout(() => setCopied(false), 2000);
    return () => clearTimeout(id);
  }, [copied]);
  if (!status.url) return <p className={classes.note}>{t('remote.noAddress')}</p>;
  const qr = status.qrSvg ? `data:image/svg+xml;charset=utf-8,${encodeURIComponent(status.qrSvg)}` : null;
  const copy = () => {
    if (!status.url) return;
    navigator.clipboard.writeText(status.url).then(
      () => {
        setCopied(true);
        notifyInfo(t('remote.copied'));
      },
      () => undefined,
    );
  };
  return (
    <div className={classes.card}>
      <div className={classes.qr}>{qr && <img src={qr} alt={t('remote.qrAlt', { url: status.url })} width={192} height={192} />}</div>
      <div className={classes.cardText}>
        <div>
          <div className={classes.cardTitle}>{t('remote.scan.title')}</div>
          <div className={classes.cardBody}>{t('remote.scan.body')}</div>
        </div>
        <div className={classes.field}>
          <div className={classes.label}>{t('remote.address')}</div>
          <div className={classes.inline}>
            <span className={classes.address}>{status.url}</span>
            <DLIconButton label={t('remote.copyAddress')} icon={copied ? IconCheck : IconCopy} variant="subtle" size="sm" onClick={copy} />
          </div>
        </div>
        <div className={classes.field}>
          <div className={classes.label}>{t('remote.code')}</div>
          <div className={classes.inline}>
            <span className={classes.code} aria-live="polite">{status.code}</span>
            <DLButton variant="subtle" size="sm" icon={IconRefresh} loading={renewing} onClick={onNewCode}>
              {t('remote.newCode')}
            </DLButton>
          </div>
        </div>
      </div>
    </div>
  );
}

function DeviceRow({ device, onRemove, busy }: { device: RemoteDevice; onRemove: () => void; busy: boolean }) {
  return (
    <div className={classes.device}>
      <Icon icon={IconDeviceMobile} size={20} />
      <div className={classes.deviceText}>
        <span className={classes.deviceName}>{device.name}</span>
        <span className={classes.deviceMeta}>
          {device.connected ? (
            <>
              <span className={classes.dot} aria-hidden />
              {t('remote.device.connected')}
            </>
          ) : (
            t('remote.device.lastUsed', { time: formatUpdated(device.lastSeenUtc) })
          )}
        </span>
      </div>
      <DLButton variant="danger" size="sm" disabled={busy} onClick={onRemove}>
        {t('remote.device.remove')}
      </DLButton>
    </div>
  );
}

function firewallText(f: FirewallStatus, port: number): string {
  if (f.state === 'ok') return t('remote.firewall.ok');
  const linux = f.kind === 'ufw' || f.kind === 'firewalld';
  if (f.state === 'blocked') {
    if (f.kind === 'windows') return t('remote.firewall.blocked.windows');
    if (f.kind === 'macos') return t('remote.firewall.blocked.macos');
    return t('remote.firewall.blocked.linux', { port });
  }
  if (f.kind === 'windows') return t('remote.firewall.unknown.windows');
  if (f.kind === 'macos') return t('remote.firewall.unknown.macos');
  return linux ? t('remote.firewall.unknown.linux', { kind: f.kind, port }) : t('remote.firewall.ok');
}

function FirewallRow({ port }: { port: number }) {
  const qc = useQueryClient();
  const fw = useQuery({ queryKey: FIREWALL_KEY, queryFn: () => invoke('remote_firewall_status', {}), staleTime: 30_000 });
  const fix = useMutation({
    mutationFn: () => invoke('remote_fix_firewall', {}),
    onSuccess: (f) => {
      qc.setQueryData(FIREWALL_KEY, f);
      notifyInfo(t('remote.firewall.fixed'));
    },
    onError: notifyError,
  });
  const f = fw.data;
  // Nothing to say on a system without a firewall in the way.
  if (f && f.kind === 'none') return null;
  const ok = f?.state === 'ok' && !f.publicNetwork;
  return (
    <div className={classes.firewall} data-ok={ok || undefined}>
      <Icon icon={ok ? IconShieldCheck : IconShieldExclamation} size={20} />
      <div className={classes.firewallText}>
        <span className={classes.deviceName}>{t('remote.firewall')}</span>
        <span className={classes.deviceMeta}>{f ? firewallText(f, port) : t('remote.firewall.checking')}</span>
        {f?.publicNetwork && <span className={classes.deviceMeta}>{t('remote.firewall.public')}</span>}
        {f && !ok && f.command && (
          <span className={classes.command}>
            {t('remote.firewall.command')} <code>{f.command}</code>
          </span>
        )}
      </div>
      {f && f.state !== 'ok' && f.canFix && (
        <DLButton variant="default" size="sm" loading={fix.isPending} onClick={() => fix.mutate()}>
          {t('remote.firewall.fix')}
        </DLButton>
      )}
    </div>
  );
}

/** Settings → Remote: turn the phone remote on, pair phones with the QR code and code, manage them. */
export function RemoteSection() {
  const { data: status } = useRemoteStatus();
  const enable = useRemoteMutation((enabled: boolean) => invoke('remote_set_enabled', { enabled }));
  const port = useRemoteMutation((p: number) => invoke('remote_set_port', { port: p }));
  const code = useRemoteMutation<void>(() => invoke('remote_new_code', {}));
  const remove = useRemoteMutation((id: string) => invoke('remote_remove_device', { id }));
  return (
    <Section title={t('settings.remote')} help={t('settings.remote.help')}>
      <SettingRow label={t('remote.enable')} help={t('remote.enable.help')} wide>
        <Switch
          aria-label={t('remote.enable')}
          checked={status?.enabled ?? false}
          disabled={!status || enable.isPending}
          onChange={(e) => enable.mutate(e.currentTarget.checked)}
        />
      </SettingRow>
      {status && <PortRow key={status.port} port={status.port} busy={port.isPending} onSave={(p) => port.mutate(p)} />}
      {status?.enabled && status.error && <p className={classes.error} role="alert">{status.error}</p>}
      {status?.running && (
        <>
          <PairCard status={status} renewing={code.isPending} onNewCode={() => code.mutate()} />
          <FirewallRow port={status.port} />
        </>
      )}
      {status && (
        <>
          <h3 className={classes.subTitle}>{t('remote.devices')}</h3>
          {status.devices.length === 0 ? (
            <p className={classes.note}>{t('remote.devices.none')}</p>
          ) : (
            status.devices.map((d) => <DeviceRow key={d.id} device={d} busy={remove.isPending} onRemove={() => remove.mutate(d.id)} />)
          )}
        </>
      )}
    </Section>
  );
}
