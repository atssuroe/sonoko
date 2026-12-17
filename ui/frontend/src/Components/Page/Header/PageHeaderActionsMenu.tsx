import React, { useCallback } from 'react';
import Icon from 'Components/Icon';
import Menu from 'Components/Menu/Menu';
import MenuButton from 'Components/Menu/MenuButton';
import MenuContent from 'Components/Menu/MenuContent';
import MenuItem from 'Components/Menu/MenuItem';
import MenuItemSeparator from 'Components/Menu/MenuItemSeparator';
import { align, icons } from 'Helpers/Props';
import { useSystemStatusData } from 'System/Status/useSystemStatus';
import { useRestart } from 'System/useSystem';
import translate from 'Utilities/String/translate';
import styles from './PageHeaderActionsMenu.module.css';

interface PageHeaderActionsMenuProps {
  onKeyboardShortcutsPress(): void;
}

function PageHeaderActionsMenu(props: PageHeaderActionsMenuProps) {
  const { onKeyboardShortcutsPress } = props;

  const { authentication } = useSystemStatusData();

  const showSignOut = authentication === 'forms' || authentication === 'oidc';

  const { mutate: restart } = useRestart();

  const handleRestartPress = useCallback(() => {
    restart();
  }, [restart]);

  return (
    <div>
      <Menu alignMenu={align.RIGHT}>
        <MenuButton
          className={styles.menuButton}
          aria-label={translate('ApplicationActions')}
        >
          <Icon
            name={icons.INTERACTIVE}
            title={translate('ApplicationActions')}
            titleWrapperClassName={styles.menuButtonIcon}
          />
        </MenuButton>

        <MenuContent>
          <MenuItem onPress={onKeyboardShortcutsPress}>
            <Icon className={styles.itemIcon} name={icons.KEYBOARD} />
            {translate('KeyboardShortcuts')}
          </MenuItem>

          <MenuItemSeparator />

          {/* Sonoko: Restart (Sonoko starts itself again in place); no Shutdown, the supervisor owns that. */}
          <MenuItem onPress={handleRestartPress}>
            <Icon className={styles.itemIcon} name={icons.RESTART} />
            {translate('Restart')}
          </MenuItem>

          {showSignOut ? (
            <>
              <MenuItemSeparator />

              <MenuItem to={`${window.Sonoko.urlBase}/logout`} noRouter={true}>
                <Icon className={styles.itemIcon} name={icons.LOGOUT} />
                {translate('Logout')}
              </MenuItem>
            </>
          ) : null}
        </MenuContent>
      </Menu>
    </div>
  );
}

export default PageHeaderActionsMenu;
