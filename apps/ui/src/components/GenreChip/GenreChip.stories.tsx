import type { Meta, StoryObj } from '@storybook/react-vite';
import { Group } from '@mantine/core';
import { GENRES, genreToken } from '../../lib/guidePrefs';
import { GenreChip } from './GenreChip';

const meta: Meta<typeof GenreChip> = {
  title: 'Primitives/GenreChip',
  component: GenreChip,
  args: { genre: 'sports', color: genreToken('sports') },
};
export default meta;
type Story = StoryObj<typeof GenreChip>;

export const Playground: Story = {};

/** Every bucket in its own color (not interactive: no hover, focus or disabled states). */
export const All: Story = {
  render: () => (
    <Group gap="md">
      {GENRES.map((g) => (
        <GenreChip key={g} genre={g} color={genreToken(g)} />
      ))}
    </Group>
  ),
};
