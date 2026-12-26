/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * The face of the M748L, the cart LIBRARY manager: the first module of the CARTS rack, two modules wide (user, 2026-12-06: "I
 * would like a library module manager", "this handles the save and the playlists all in the dot matrix style").
 *
 *   PLAYLIST   The playlist that the PL400s play, on a red screen. A click shows the list of playlists. BACK / NEXT
 *              step through them. SAVE keeps each playlist in the TAP (on while some changes are not kept). SAVE AS
 *              names a copy on the dot keyboard and plays it. DELETE, pushed two times, removes the playlist. MATCH makes
 *              each cart start at the same loudness (the Tap measures each file, ITU-R BS.1770).
 *   LIBRARY    The files in the library folder (~/Music/Carts on the computer of the TAP), one red line each. The
 *              picked file is green. ◀ ▶ change the page. ADD puts the picked file at the end of the playlist. RESCAN
 *              reads the folder again.
 *   TRACKS     The playlist in order, with its place before each name (PL400 #1 plays 1-4, #2 plays 5-8 …). ◀ ▶
 *              change the page. UP / DOWN move the picked track. REMOVE takes it out.
 *
 * Why a separate file: the face is one module. Used by: src/views/carts-view.ts.
 */

import { carts, nameOf, clock } from '../../src/modules/carts-client';
import { dotNameSvg, fitDots, setDotName } from '../../src/views/xtm/lib/dot-name';
import { openDotMenu, dotMenuOpenFrom, closeDotMenu } from '../../src/views/xtm/lib/dot-select';
import { openDotKeyboard } from '../../src/views/xtm/lib/dot-keyboard';

/** Escapes text for HTML (HyperText Markup Language). */
const escapeHtml = (text: unknown) => String(text ?? '').replace(/[&<>"]/g, (character) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[character]!));
/** The characters in each line, and the lines on each page. Why: the red lists have a fixed size. */
const COLUMNS = 16;
const LINES = 7;

/** The picks and the pages of this browser, and the time of the first DELETE push. Why: the TAP does not keep them. */
const ui = { libraryPage: 0, playlistPage: 0, libraryPick: '', playlistPick: -1, deleteArmed: 0 };

/** Draws one red line of a list, green when picked (the style class `.wbs-sels-dm`). It has a fixed width; a longer name is cut to fit. Why: all the lists use it. */
function line(text: string, attributes: string, on: boolean, title: string): string {
  const fitted = fitDots(text.toUpperCase(), COLUMNS);
  return `<button type="button" class="wbs-sel${on ? ' active' : ''}" aria-pressed="${on}" ${attributes} title="${escapeHtml(title)}"><span class="dm-name" style="--dm-cols:${COLUMNS}"><span class="dm-sr">${escapeHtml(text)}</span>`
    + dotNameSvg(fitted, COLUMNS, 'red').replace('<svg ', '<svg class="dm-r" ') + dotNameSvg(fitted, COLUMNS, 'green').replace('<svg ', '<svg class="dm-g" ') + '</span></button>';
}
/** An empty line. Why: each list shows LINES lines, also when it has fewer items. */
const blankLine = '<div class="wbs-sel cl-blank" aria-hidden="true"></div>';

/** Gives the number of pages for `lineCount` lines (at least 1). */
const pages = (lineCount: number) => Math.max(1, Math.ceil(lineCount / LINES));
/** Draws one key; it is disabled without the TAP. Why: all the groups use it. */
const key = (label: string, attributes: string, title: string, on = false, enabled = true) =>
  `<button type="button" class="wbs-key${on ? ' active' : ''}" aria-pressed="${on}" ${attributes} title="${escapeHtml(title)}"${enabled && carts.online ? '' : ' disabled'}>${label}</button>`;

/** Draws the LIBRARY group: one page of files and its keys. */
function libraryGroup(): string {
  const library = carts.state.library;
  ui.libraryPage = Math.min(ui.libraryPage, pages(library.length) - 1);
  const shown = library.slice(ui.libraryPage * LINES, ui.libraryPage * LINES + LINES);
  const lines = shown.map((item) => line(item.name, `data-cl-lib="${escapeHtml(item.path)}"`, item.path === ui.libraryPick, `${item.path} · ${clock(item.secs)}`));
  if (!library.length) lines.push(line(carts.online ? 'NO FILES' : 'NO TAP', 'data-cl-none disabled', false, carts.online ? `Put audio files in ${carts.state.dir}, then RESCAN` : 'Start the Ward-Beck Audio Tap: it holds the library'));
  while (lines.length < LINES) lines.push(blankLine);
  const samples = carts.state.samples;
  const note = samples?.state === 'loading' ? `LOADING SAMPLE TRACKS ${samples.loaded}/${samples.total || '…'}` : samples?.message ?? '';
  return `<div class="wbs-mod-grp cl-list" data-title="LIBRARY ${ui.libraryPage + 1}/${pages(library.length)}" title="${escapeHtml(carts.state.dir)}">
      ${note ? `<div class="cl-samples" role="status">${escapeHtml(note)}</div>` : ''}
      <div class="wbs-sels wbs-sels-dm" role="listbox" aria-label="Library">${lines.join('')}</div>
      <div class="wbs-keys" style="--wbs-keys:4">${key('◀', 'data-cl-page="lib:-1"', 'The page before')}${key('▶', 'data-cl-page="lib:1"', 'The next page')}${key('ADD', 'data-cl-add', 'ADD the picked file at the end of the playlist', false, !!ui.libraryPick)}${key('RESCAN', 'data-cl-rescan', `Read the library folder again (${carts.state.dir})`)}</div>
    </div>`;
}

/** Draws the TRACKS group: one page of the playlist and its keys. */
function tracksGroup(): string {
  const tracks = carts.state.tracks;
  ui.playlistPage = Math.min(ui.playlistPage, pages(tracks.length) - 1);
  if (ui.playlistPick >= tracks.length) ui.playlistPick = -1;
  const from = ui.playlistPage * LINES;
  const lines = tracks.slice(from, from + LINES).map((path, offset) => {
    const place = from + offset;
    return line(`${String(place + 1).padStart(2, '0')} ${path ? nameOf(carts.state, path) : '-'}`, `data-cl-track="${place}"`, place === ui.playlistPick, path ? `${place + 1}: ${path}` : `${place + 1}: empty`);
  });
  while (lines.length < LINES) lines.push(blankLine);
  const picked = ui.playlistPick >= 0;
  return `<div class="wbs-mod-grp cl-list" data-title="TRACKS ${ui.playlistPage + 1}/${pages(tracks.length)}">
      <div class="wbs-sels wbs-sels-dm" role="listbox" aria-label="The playlist's tracks">${lines.join('')}</div>
      <div class="wbs-keys" style="--wbs-keys:5">${key('◀', 'data-cl-page="pl:-1"', 'The page before')}${key('▶', 'data-cl-page="pl:1"', 'The next page')}${key('UP', 'data-cl-move="-1"', 'Move the picked track up', false, picked)}${key('DOWN', 'data-cl-move="1"', 'Move the picked track down', false, picked)}${key('REMOVE', 'data-cl-remove', 'Take the picked track out of the playlist', false, picked)}</div>
    </div>`;
}

/** Draws the PLAYLIST group: the screen and its keys. DELETE is armed for 3 seconds after the first push. */
function playlistGroup(): string {
  const state = carts.state, armed = Date.now() - ui.deleteArmed < 3000;
  const matching = state.match === true;
  const matchTitle = state.match === undefined && carts.online ? 'MATCH: this Audio Tap has no loudness matching: install a newer one'
    : `MATCH: each cart starts at -23 LUFS (Loudness Units relative to Full Scale), its peak at or under -1 dBFS (lit: on)`;
  return `<div class="wbs-mod-grp cl-pl" data-title="PLAYLIST">
      <span class="dm-name cl-pl-scr" role="button" tabindex="0" aria-haspopup="listbox" data-cl-pl-scr aria-label="${escapeHtml(`Playlist ${state.current}: the list`)}" title="${escapeHtml(`${state.current}: ${state.tracks.length} tracks${state.dirty ? ' · changes not saved' : ''}`)}"></span>
      <div class="wbs-keys" style="--wbs-keys:6">${key('BACK', 'data-cl-step="-1"', 'The playlist before', false, state.playlists.length > 1)}${key('NEXT', 'data-cl-step="1"', 'The next playlist', false, state.playlists.length > 1)}${key('SAVE', 'data-cl-save', state.dirty ? 'SAVE: keep the changes (lit: not kept yet)' : 'SAVE: every playlist kept', state.dirty)}${key('SAVE AS', 'data-cl-save-as', 'SAVE AS: a copy under a new name')}${key('DELETE', 'data-cl-delete', armed ? 'Press again to throw this playlist away' : 'DELETE: press twice', armed, state.playlists.length > 1)}${key('MATCH', 'data-cl-match', matchTitle, matching, state.match !== undefined)}</div>
    </div>`;
}

/** Draws the whole LIBRARY module. Why: the carts view puts it first in the rack. */
export function libraryHtml(): string {
  return `<section class="wbs-mod cl-mod" aria-label="Cart library" title="${escapeHtml(`The cart library: ${carts.state.dir || 'the TAP\'s ~/Music/Carts'}`)}">
    <div class="wbs-mod-top"><span>WBS</span><i class="wbs-screw"></i><span>M748L</span></div>
    ${playlistGroup()}${libraryGroup()}${tracksGroup()}
    <div class="wbs-mod-does">CART LIBRARY</div>
  </section>`;
}

/** Updates the playlist name on its screen: green while a cart plays, red when no cart plays. Why: the carts view calls it after each answer of the TAP. */
export function paintLibrary(root: ParentNode): void {
  const screen = root.querySelector<HTMLElement>('[data-cl-pl-scr]');
  if (!screen) return;
  const live = carts.state.modules.some((module) => module.carts.some((cart) => cart.playing));
  const text = carts.online ? carts.state.current : 'NO TAP';
  const look = `${text}|${live}`;
  if (screen.dataset.dm !== look) { screen.dataset.dm = look; setDotName(screen, text, COLUMNS, live ? 'green' : 'red'); }
}

/** Handles a click in the LIBRARY. Gives true when the click was for the LIBRARY (it calls `redraw` when needed). Why: the carts view sends each click here first. */
export function libraryClick(clickEvent: Event, redraw: () => void): boolean {
  const target = clickEvent.target as HTMLElement;
  const state = carts.state;
  const screen = target.closest<HTMLElement>('[data-cl-pl-scr]');
  if (screen) {
    clickEvent.preventDefault();
    if (dotMenuOpenFrom(screen)) { closeDotMenu(); return true; }
    openDotMenu(screen, state.playlists.map((playlist) => ({ value: playlist, label: playlist })), state.current, (picked) => { if (picked !== state.current) void carts.send({ select: picked }); }, screen, 'Playlist');
    return true;
  }
  const button = target.closest<HTMLButtonElement>('button');
  if (!button || button.disabled || !button.closest('.cl-mod')) return false;
  if (button.dataset.clLib !== undefined) { ui.libraryPick = ui.libraryPick === button.dataset.clLib ? '' : button.dataset.clLib; redraw(); return true; }
  if (button.dataset.clTrack !== undefined) { const place = +button.dataset.clTrack; ui.playlistPick = ui.playlistPick === place ? -1 : place; redraw(); return true; }
  if (button.dataset.clPage) {
    const [which, direction] = button.dataset.clPage.split(':') as ['lib' | 'pl', string];
    const pageCount = pages(which === 'lib' ? state.library.length : state.tracks.length);
    const pageKey = which === 'lib' ? 'libraryPage' : 'playlistPage';
    ui[pageKey] = (ui[pageKey] + +direction + pageCount) % pageCount;
    redraw();
    return true;
  }
  if (button.dataset.clAdd !== undefined && ui.libraryPick) {
    void carts.send({ add: ui.libraryPick }).then(() => { ui.playlistPage = pages(carts.state.tracks.length) - 1; ui.playlistPick = carts.state.tracks.length - 1; redraw(); });
    return true;
  }
  if (button.dataset.clRescan !== undefined) { void carts.send({ rescan: true }); return true; }
  if (button.dataset.clMove && ui.playlistPick >= 0) {
    const direction = +button.dataset.clMove, to = ui.playlistPick + direction;
    if (to < 0 || to >= state.tracks.length) return true;
    void carts.send({ move: [ui.playlistPick, direction] }).then(() => { ui.playlistPick = to; ui.playlistPage = Math.floor(to / LINES); redraw(); });
    return true;
  }
  if (button.dataset.clRemove !== undefined && ui.playlistPick >= 0) { void carts.send({ remove: ui.playlistPick }); ui.playlistPick = -1; return true; }
  if (button.dataset.clStep) {
    const index = state.playlists.indexOf(state.current), playlistCount = state.playlists.length;
    void carts.send({ select: state.playlists[(index + +button.dataset.clStep + playlistCount) % playlistCount] });
    return true;
  }
  if (button.dataset.clMatch !== undefined) { void carts.send({ match: !state.match }); return true; }
  if (button.dataset.clSave !== undefined) { void carts.send({ save: true }); return true; }
  if (button.dataset.clSaveAs !== undefined) {
    openDotKeyboard({ title: 'PLAYLIST', value: state.current, max: COLUMNS, words: state.playlists, done: (name) => { if (name) void carts.send({ save_as: name }); } });
    return true;
  }
  if (button.dataset.clDelete !== undefined) {
    if (Date.now() - ui.deleteArmed < 3000) { ui.deleteArmed = 0; void carts.send({ delete: state.current }); }
    else { ui.deleteArmed = Date.now(); redraw(); setTimeout(redraw, 3100); }
    return true;
  }
  return false;
}
