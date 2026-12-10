import type { Meta, StoryObj } from '@storybook/react-vite';
import { Stack, Switch } from '@mantine/core';
import { StateRow, demoStateProps, pseudoStates } from '../../components/StateRow';
import { DiscordSettings, type DiscordPrefs } from './DiscordSection';

const ON: DiscordPrefs = { discordPresence: true, discordPresenceHideDetails: false, discordPresenceButton: true };
const noop = () => undefined;

const meta: Meta = { title: 'Settings/Discord', parameters: pseudoStates };
export default meta;

export const On: StoryObj = { render: () => <div style={{ maxWidth: 820 }}><DiscordSettings value={ON} onChange={noop} /></div> };

/** Presence off: the two options below it are disabled. */
export const Off: StoryObj = {
  render: () => <div style={{ maxWidth: 820 }}><DiscordSettings value={{ ...ON, discordPresence: false }} onChange={noop} /></div>,
};

export const Saving: StoryObj = { render: () => <div style={{ maxWidth: 820 }}><DiscordSettings value={ON} onChange={noop} saving /></div> };

export const States: StoryObj = {
  render: () => (
    <Stack>
      <StateRow title="Switch">
        {(s) => {
          // A switch has no spinner: "loading" is the disabled look it has while a change saves.
          const { loading, ...props } = demoStateProps(s);
          return <Switch aria-label={s} defaultChecked {...props} disabled={Boolean(props.disabled) || Boolean(loading)} />;
        }}
      </StateRow>
    </Stack>
  ),
};
