// All the words on the page live here, so copy edits never touch layout code.
// Status facts come from the repo README; keep them in step when it changes.

// the live repo. switch to https://github.com/summythq/anathema once the transfer is done
// (github then redirects the old url to the new one, never the other way round).
export const REPO = "https://github.com/riftaway7-code/anathema";
export const DISCORD = "https://discord.gg/ZSQxYC8RT7";
export const TODO = `${REPO}/blob/main/TODO.md`;
export const CONTRIBUTING = `${REPO}/blob/main/CONTRIBUTING.md#working-on-the-code`;
export const README = `${REPO}#readme`;
export const SUMMYT = "https://summyt.net";

export const nav = [
  { label: "How it works", href: "#story" },
  { label: "Status", href: "#status" },
  { label: "FAQ", href: "#faq" },
  { label: "Get involved", href: "#help" },
];

export const cta = {
  discord: { label: "Join the Discord", href: DISCORD },
  github: { label: "Star on GitHub", href: REPO },
};

export const hero = {
  eyebrow: "Early research. Runs in QEMU today.",
  title: "macOS 27 on a regular PC.",
  sub: "Anathema is our own UEFI loader. It boots Apple's real Intel kernel and userspace, with no OpenCore.",
};

// the scroll story (site/render/monitor.py). the monitor is a studio render; the screen shows
// real qemu captures of anathema booting. chapters are ranges of scroll progress (0 to 1);
// hold is the frame reduced motion shows for that chapter.
export const story = {
  frames: 160,
  large: "/story/1280",
  small: "/story/720",
  width: 1280,
  height: 720,
  alt: "A PC monitor seen from behind, its ink-blue back carrying the summyt Sunpeak, under a night sky",
  caption: "Studio render. The screen shows real captures of Anathema booting in QEMU.",
  chapters: [
    { place: "hero", from: 0, to: 0.12, hold: 0 },
    {
      place: "left",
      from: 0.16,
      to: 0.3,
      hold: 0.25,
      title: "It starts with our loader.",
      text: "Your PC's own firmware hands off to anathema-xboot, which gives the kernel what a Mac's firmware would: a memory map, a device tree, boot arguments.",
    },
    {
      place: "low",
      from: 0.34,
      to: 0.46,
      hold: 0.44,
      kicker: "anathema-xboot: native x86_64 macOS kernel loader",
      title: "Every line here is real.",
      text: "That is the loader's own boot text, captured from the emulator's screen.",
    },
    {
      place: "low",
      from: 0.52,
      to: 0.7,
      hold: 0.62,
      kicker: "Darwin Kernel Version 27.2.0 · RELEASE_X86_64",
      title: "Then Apple's own kernel.",
      text: "xnu-13432, the macOS 27.2 Intel kernel, patched in memory by the loader. This is its boot log, unedited.",
    },
    {
      place: "left",
      from: 0.74,
      to: 0.86,
      hold: 0.84,
      title: "Apple's drivers. Apple's launchd.",
      text: "Storage, USB and file systems from Apple's own kexts, linked into one collection by our tool. Then launchd, dyld and the recovery environment, as Apple ships them.",
    },
    {
      place: "right",
      from: 0.9,
      to: 1.01,
      hold: 1,
      title: "On a PC Apple never made.",
      text: "Where the kernel expects something only a Mac provides, the loader adds a small stand-in: a commpage hook, a sandbox policy, AMFI and EFI runtime services.",
    },
  ],
};

export const status = {
  title: "Where it stands",
  updated: "Updated 29 Nov 2026",
  sub: "Tested in QEMU with USB, SATA and NVMe disks. In QEMU, WindowServer starts and recovery reaches its keyboard and mouse setup screen, using a fix not merged yet and a QEMU-only workaround. On a real PC, the kernel, launchd and most daemons start, but WindowServer has not. Clear skies means it works in QEMU; partly cloudy means it is in progress. Every line was written by an AI (Claude Code) under human direction, and none of it has been audited.",
  labels: { works: "Clear skies", progress: "Partly cloudy", none: "Not yet" },
  rows: [
    { state: "works", name: "Own UEFI loader", text: "Starts the macOS 27.2 Intel kernel from a USB stick, with boot text on screen." },
    { state: "works", name: "Kext collection", text: "AHCI, NVMe, USB storage, APFS and HFS+, linked by our own tool." },
    { state: "works", name: "Real userspace", text: "Apple's launchd, dyld and the dyld shared cache run on the kernel." },
    { state: "works", name: "Recovery environment", text: "Apple's x86_64 BaseSystem boots from APFS and stays up." },
    { state: "works", name: "Intel and AMD", text: "Haswell to Cascade Lake in QEMU. AMD is detected and patched, one core for now." },
    { state: "works", name: "Stick builder", text: "Tools that build the bootable USB image: loader, kernel, drivers and a root partition." },
    { state: "works", name: "WindowServer in QEMU", text: "Starts and stays up on Apple's generic framebuffer driver. Not on real hardware yet." },
    { state: "progress", name: "Graphics", text: "The NVIDIA driver by NullMoth is being wired in so WindowServer and the installer can draw on real hardware." },
    { state: "progress", name: "Windows setup app", text: "Builds the stick for you. In the repo, not yet tried on a real Windows PC." },
    { state: "progress", name: "Keyboard and mouse", text: "USB HID in the recovery environment." },
    { state: "progress", name: "Real hardware", text: "First boots on real boards, NVMe and USB." },
  ],
  none: ["Wi-Fi", "Audio", "Bluetooth", "Sleep", "AMD multi-core", "WindowServer on real PCs"],
};

export const notes = {
  title: "Before you try it",
  lede: { text: "The full status is in the", link: { label: "README", href: README } },
  items: [
    {
      q: "What hardware does it target?",
      a: "x86-64 PCs that boot UEFI from USB. Intel CPUs (Haswell to Cascade Lake tested in QEMU) and AMD (detected and patched, one core for now). NVIDIA graphics through NullMoth's driver is in progress. No Wi-Fi, audio or Bluetooth yet.",
    },
    {
      q: "How do I try it?",
      a: "There is no one-click download yet. Build the stick with the scripts in tools/ (see CONTRIBUTING.md), or boot it in QEMU first. Ask in #hardware-support before you boot a real PC.",
    },
    {
      q: "Is it safe for my PC?",
      a: "Use a spare USB stick, since building it erases the stick. This is untested research software, so back up anything you care about first.",
    },
    {
      q: "Is there Apple software in the repo?",
      a: "No. The repo holds only Anathema's code. The setup tool downloads Apple's kernel and drivers from public Kernel Debug Kits, on your own machine.",
    },
    {
      q: "Is this a Hackintosh?",
      a: "In a sense. It runs Intel macOS on a PC, but with its own UEFI loader instead of OpenCore, and a kext collection it builds itself from Apple's Kernel Debug Kits.",
    },
    {
      q: "Who wrote it?",
      a: "Every line was written by an AI (Claude Code) under human direction. It has bugs and has not been audited. Read it as a research log that happens to work.",
    },
    {
      q: "Is this legal?",
      a: "Apple licenses macOS for Apple-branded hardware. Anathema is research into how the platform works, and what you do with it is your responsibility.",
    },
  ],
};

export const help = {
  title: "Help it reach real hardware.",
  sub: "Boot the stick on your PC and post your CPU, board and GPU. A photo of the boot screen helps most.",
  channel: "#hardware-support",
  items: [
    { name: "Build the stick", text: "No download yet. The scripts in tools/ build it.", link: { label: "Read CONTRIBUTING.md", href: CONTRIBUTING } },
    { name: "Report what breaks", text: "Post the exact boot text and your hardware.", channel: "#bug-reports", link: { label: "Open the Discord", href: DISCORD } },
    { name: "Pick a task", text: "Sandbox policy, graphics and AMD multi-core are open.", link: { label: "Open TODO.md", href: TODO } },
  ],
};

export const footer = {
  line: "MIT licensed, with exceptions listed in the README. Not affiliated with Apple. macOS is a trademark of Apple Inc.",
  links: [
    { label: "GitHub", href: REPO },
    { label: "Discord", href: DISCORD },
    { label: "README", href: README },
  ],
  studio: { label: "A summyt project", href: SUMMYT },
  tagline: "Small software, big sky.",
};
