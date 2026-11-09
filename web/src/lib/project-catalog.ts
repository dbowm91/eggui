import {
  BookOpen,
  Briefcase,
  Calendar,
  Camera,
  ChartLine,
  Code,
  Dumbbell,
  FlaskConical,
  Folder,
  Gamepad2,
  Globe,
  GraduationCap,
  Heart,
  House,
  Leaf,
  Lightbulb,
  Music2,
  Palette,
  PenLine,
  Plane,
  Rocket,
  Shield,
  Star,
  Target,
  Utensils,
  Wrench
} from '@lucide/svelte';
import type { Component } from 'svelte';

export type ProjectIconDefinition = {
  key: string;
  label: string;
  component: Component;
};

export type ProjectColorDefinition = {
  key: string;
  label: string;
};

/** Stable slug shape shared with the server so a key can never carry markup or CSS. */
export const projectKeyPattern = /^[a-z][a-z0-9-]{0,31}$/;

export const defaultProjectIcon = 'folder';
export const defaultProjectColor = 'slate';

/**
 * A curated, tree-shaken set of icons for general chat situations. The client
 * owns the renderable catalog: the server validates only the key shape, so an
 * unknown but well-formed key from a future bundle falls back here.
 */
export const projectIcons: ProjectIconDefinition[] = [
  { key: 'folder', label: 'Folder', component: Folder },
  { key: 'briefcase', label: 'Briefcase', component: Briefcase },
  { key: 'book-open', label: 'Book', component: BookOpen },
  { key: 'graduation-cap', label: 'Study', component: GraduationCap },
  { key: 'code', label: 'Code', component: Code },
  { key: 'flask-conical', label: 'Research', component: FlaskConical },
  { key: 'lightbulb', label: 'Ideas', component: Lightbulb },
  { key: 'pen-line', label: 'Writing', component: PenLine },
  { key: 'palette', label: 'Design', component: Palette },
  { key: 'chart-line', label: 'Analytics', component: ChartLine },
  { key: 'globe', label: 'Web', component: Globe },
  { key: 'home', label: 'Home', component: House },
  { key: 'heart', label: 'Personal', component: Heart },
  { key: 'star', label: 'Favorites', component: Star },
  { key: 'rocket', label: 'Launch', component: Rocket },
  { key: 'target', label: 'Goals', component: Target },
  { key: 'calendar', label: 'Planning', component: Calendar },
  { key: 'music', label: 'Music', component: Music2 },
  { key: 'camera', label: 'Photos', component: Camera },
  { key: 'gamepad-2', label: 'Games', component: Gamepad2 },
  { key: 'dumbbell', label: 'Fitness', component: Dumbbell },
  { key: 'utensils', label: 'Food', component: Utensils },
  { key: 'plane', label: 'Travel', component: Plane },
  { key: 'leaf', label: 'Nature', component: Leaf },
  { key: 'shield', label: 'Security', component: Shield },
  { key: 'wrench', label: 'Build', component: Wrench }
];

/**
 * Named colors only. Each key resolves to a `--project-hue` token that the
 * stylesheet mixes with the active theme text color, so the same key stays
 * legible in all five appearances without per-theme overrides.
 */
export const projectColors: ProjectColorDefinition[] = [
  { key: 'slate', label: 'Slate' },
  { key: 'blue', label: 'Blue' },
  { key: 'violet', label: 'Violet' },
  { key: 'green', label: 'Green' },
  { key: 'amber', label: 'Amber' },
  { key: 'orange', label: 'Orange' },
  { key: 'rose', label: 'Rose' },
  { key: 'teal', label: 'Teal' },
  { key: 'cyan', label: 'Cyan' }
];

const iconsByKey = new Map(projectIcons.map(definition => [definition.key, definition]));
const colorsByKey = new Map(projectColors.map(definition => [definition.key, definition]));

export function projectIconFor(key: string | null | undefined): ProjectIconDefinition {
  if (key && projectKeyPattern.test(key)) {
    const found = iconsByKey.get(key);
    if (found) return found;
  }
  return iconsByKey.get(defaultProjectIcon)!;
}

export function projectColorFor(key: string | null | undefined): ProjectColorDefinition {
  if (key && projectKeyPattern.test(key)) {
    const found = colorsByKey.get(key);
    if (found) return found;
  }
  return colorsByKey.get(defaultProjectColor)!;
}

export function projectColorKey(key: string | null | undefined): string {
  return projectColorFor(key).key;
}
