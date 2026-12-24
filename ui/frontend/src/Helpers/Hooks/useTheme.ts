import { useEffect, useLayoutEffect, useState } from 'react';
import { useUiSettingsValues } from 'Settings/UI/useUiSettings';
import { paletteThemes } from 'Styles/Themes/palettes';

/**
 * The theme to apply: `light`, `dark` (Auto resolved by the system's preference), or a palette theme's ID.
 */
const useTheme = (): string => {
  const { theme } = useUiSettingsValues();
  const selectedTheme = theme ?? window.Sonoko.theme;
  const [resolvedTheme, setResolvedTheme] = useState(() => {
    if (selectedTheme === 'auto') {
      return window.matchMedia('(prefers-color-scheme: dark)').matches
        ? 'dark'
        : 'light';
    }

    return selectedTheme;
  });

  useEffect(() => {
    if (selectedTheme !== 'auto') {
      setResolvedTheme(selectedTheme);
      return;
    }

    const applySystemTheme = () => {
      setResolvedTheme(
        window.matchMedia('(prefers-color-scheme: dark)').matches
          ? 'dark'
          : 'light'
      );
    };

    applySystemTheme();

    window
      .matchMedia('(prefers-color-scheme: dark)')
      .addEventListener('change', applySystemTheme);

    return () => {
      window
        .matchMedia('(prefers-color-scheme: dark)')
        .removeEventListener('change', applySystemTheme);
    };
  }, [selectedTheme]);

  return resolvedTheme;
};

export default useTheme;

/** Sonoko: whether a theme is light or dark, for the few places that pick an image or a colour by it. */
export const themeKind = (theme: string): 'dark' | 'light' => {
  if (theme === 'dark' || theme === 'light') {
    return theme;
  }

  return paletteThemes.find((palette) => palette.id === theme)?.kind ?? 'dark';
};

const readThemeVar = (color: string) =>
  getComputedStyle(document.documentElement)
    .getPropertyValue(`--${color}`)
    .trim();

export const useThemeColor = (color: string) => {
  const theme = useTheme();
  const [value, setValue] = useState(() => readThemeVar(color));

  useLayoutEffect(() => {
    setValue(readThemeVar(color));
  }, [color, theme]);

  return value;
};
