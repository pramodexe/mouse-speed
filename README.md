# Mouse Speed

A small app for KDE Plasma that makes your cursor travel further when you move your mouse. Useful when your mouse has no DPI button.

Drag the slider and feel the change right away. KDE itself stops at 2x. This app can go up to 8x.

## Install

You need KDE Plasma 6 on Wayland, on Arch Linux or a system based on it (CachyOS, EndeavourOS, Manjaro).

```
git clone https://github.com/pramodexe/mouse-speed
cd mouse-speed/packaging
makepkg -si
```

Then open **Mouse Speed** from your app menu.

## Use

1. Drag the slider until the speed feels right. It is remembered after a restart.
2. To go past 2x, press **Unlock 8x**, type your password, then log out and log in once.

If you have more than one mouse, pick it from the list at the top. Each mouse keeps its own speed.

## Remove

```
sudo pacman -R mouse-speed
```

Log out and log in to finish. This also takes away the 8x unlock.

## License

MIT
