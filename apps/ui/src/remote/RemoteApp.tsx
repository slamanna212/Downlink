import { useState } from 'react';
import { Loader } from '@mantine/core';
import { IconCircleCheck, IconPlugConnectedX } from '@tabler/icons-react';
import { useCaps } from '../api/queries';
import logo from '../assets/logo.svg';
import { Icon } from '../components/Icon/Icon';
import { t } from '../lib/i18n';
import { unpair, useRemote } from './connection';
import { GuideSheet } from './GuideSheet';
import { PairScreen } from './PairScreen';
import { PlayerView } from './PlayerView';
import type { RemoteSnapshot } from './protocol';
import { AudioSheet, InfoSheet, KeypadSheet, NameSheet, StreamSheet, SubtitleSheet } from './sheets';
import { useSheet } from './ui';
import { PickerSheet, WallView } from './WallView';
import classes from './Remote.module.css';

type Tab = 'player' | 'multiview' | 'command';
const TABS: Tab[] = ['player', 'multiview', 'command'];

const tabOf = (view: RemoteSnapshot['view']): Tab | null => (view === 'other' ? null : view);

function Sheets({ snap }: { snap: RemoteSnapshot }) {
  const sheet = useSheet((s) => s.sheet);
  const { caps } = useCaps();
  switch (sheet) {
    case 'audio': return <AudioSheet snap={snap} />;
    case 'subs': return <SubtitleSheet snap={snap} />;
    case 'stream': return <StreamSheet snap={snap} />;
    case 'info': return <InfoSheet snap={snap} />;
    case 'keypad': return <KeypadSheet />;
    case 'guide': return <GuideSheet snap={snap} hasDvr={caps.dvr} />;
    case 'picker': return <PickerSheet snap={snap} />;
    case 'name': return <NameSheet snap={snap} />;
    default: return null;
  }
}

function Controls({ snap, online }: { snap: RemoteSnapshot; online: boolean }) {
  // The tab follows what the computer shows; tapping a tab looks at it without changing the screen.
  const follow = tabOf(snap.view);
  const [picked, setPicked] = useState<{ tab: Tab; while: RemoteSnapshot['view'] } | null>(null);
  const tab: Tab = picked && picked.while === snap.view ? picked.tab : (follow ?? 'player');
  return (
    <>
      <div className={classes.segments} role="tablist">
        {TABS.map((x) => (
          <button
            key={x}
            type="button"
            role="tab"
            aria-selected={tab === x}
            className={classes.segment}
            data-on={tab === x || undefined}
            disabled={x !== 'player' && !snap.multiviewAvailable}
            onClick={() => setPicked({ tab: x, while: snap.view })}
          >
            {t(`remote.view.${x}`)}
          </button>
        ))}
      </div>
      {!online && <div className={classes.offline} role="status">{t('remote.reconnecting')}</div>}
      <div className={classes.scroll} aria-disabled={!online || undefined} style={online ? undefined : { opacity: 0.5, pointerEvents: 'none' }}>
        {tab === 'player' ? <PlayerView snap={snap} /> : <WallView snap={snap} tab={tab} />}
      </div>
      <Sheets snap={snap} />
    </>
  );
}

export function RemoteApp() {
  const { status, hostName, snapshot, toast } = useRemote();

  if (status === 'unpaired') {
    return (
      <div className={classes.app}>
        <PairScreen />
      </div>
    );
  }

  const online = status === 'connected';
  const where = snapshot ? t(`remote.view.${snapshot.view}`) : '';

  return (
    <div className={classes.app}>
      <header className={classes.header}>
        <img src={logo} alt="" className={classes.headerLogo} />
        <div className={classes.headerText}>
          <span className={`${classes.hostName} ${classes.ellipsis}`}>{hostName || location.hostname}</span>
          <span className={classes.linkState} role="status">
            <span className={classes.linkDot} data-off={!online || undefined} />
            {online ? t('remote.connected', { where }) : t('remote.reconnecting')}
          </span>
        </div>
        <button type="button" className={classes.iconBtn} aria-label={t('remote.disconnect')} onClick={() => void unpair()}>
          <Icon icon={IconPlugConnectedX} size={20} />
        </button>
      </header>
      {snapshot ? (
        <Controls snap={snapshot} online={online} />
      ) : (
        <div className={classes.pairHead}>
          <Loader size="sm" color="iris" />
        </div>
      )}
      {toast && (
        <div className={classes.toast} role="status" aria-live="polite">
          <Icon icon={IconCircleCheck} size={20} />
          <span>{toast}</span>
        </div>
      )}
    </div>
  );
}
