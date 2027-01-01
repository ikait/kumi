'use strict';
// 印刷所に渡す PDF の設定と書き出し。

const PRESS_STORE = `${STORE}-press`;
const BUNDLED = 'Japan Color 2011 Coated';
const PROFILE_LIMIT = 20e6;

/** 印刷所から受け取った色の定義。name は定義の中に書かれた名前。 */
let ownProfile;
let bundledProfile;
/** 選んでいる色の定義。同梱のものは bundled、印刷所のものは own。 */
let profile = 'bundled';

function pressSettings() {
  const now = new Date();
  return {
    bleed: $('press-bleed').valueAsNumber,
    marks: $('press-marks').checked,
    date: [now.getUTCFullYear(), now.getUTCMonth() + 1, now.getUTCDate(), now.getUTCHours(), now.getUTCMinutes(), now.getUTCSeconds()],
  };
}

function listProfiles(selected) {
  profile = selected;
  $('press-profile').replaceChildren(
    new Option(`${BUNDLED}（コート紙）`, 'bundled'),
    ...(ownProfile ? [new Option(ownProfile.name, 'own')] : []),
    new Option('印刷所の色の定義（ICC ファイル）を選ぶ…', 'choose'),
  );
  $('press-profile').value = selected;
}

function rememberPress() {
  try {
    localStorage.setItem(PRESS_STORE, JSON.stringify({ bleed: $('press-bleed').value, marks: $('press-marks').checked, own: profile === 'own' }));
  } catch {}
}

async function recallPress() {
  let saved = {};
  try {
    saved = JSON.parse(localStorage.getItem(PRESS_STORE)) ?? {};
  } catch {}
  ownProfile ??= await browserStore('profiles', 'readonly', (store) => store.get('own')).catch(() => undefined);
  $('press-bleed').value = saved.bleed ?? 3;
  $('press-marks').checked = saved.marks ?? true;
  listProfiles(saved.own && ownProfile ? 'own' : 'bundled');
}

function pressNote(message) {
  $('press-note').hidden = !message;
  $('press-note').textContent = message;
}

function showPressIssues(found) {
  const millimetres = (points) => Math.round(points / 72 * 254) / 10;
  const count = sheet.pages.length;
  const rest = count % 4;
  $('press-size').textContent = `仕上がり ${millimetres(sheet.width)} × ${millimetres(sheet.height)} mm、${count} ページ`;
  const items = found.map(({ page, message }) => {
    const item = document.createElement('li');
    const go = document.createElement('button');
    go.type = 'button';
    go.textContent = `${page} ページ目`;
    go.addEventListener('click', () => {
      $('press').close();
      $('pages').children[page - 1].scrollIntoView({ block: 'start', inline: 'nearest' });
    });
    item.append(go, message);
    return item;
  });
  if (count > 4 && rest) {
    const item = document.createElement('li');
    item.textContent = `二つ折りにして中央を針金でとじる冊子（中綴じ）は、ページ数を 4 の倍数にします。あと ${4 - rest} ページ必要です。`;
    items.push(item);
  }
  $('press-issues').replaceChildren(...items);
}

async function openPress() {
  $('press-open').disabled = true;
  try {
    stopEditing();
    clearTimeout(timer);
    await refresh();
    if (!sheet) return;
    await recallPress();
    pressNote('');
    showPressIssues(await call('pressCheck'));
    $('press').showModal();
  } catch (error) {
    showWarning(error.message);
  } finally {
    $('press-open').disabled = !sheet;
  }
}

async function chooseProfile(file) {
  if (!file) return;
  try {
    if (file.size > PROFILE_LIMIT) throw new Error('20 MB までのファイルを選んでください。');
    const bytes = await file.arrayBuffer();
    loadedProfile = undefined;
    const name = await call('profile', { bytes });
    ownProfile = { name: name || file.name, bytes };
    loadedProfile = 'own';
    listProfiles('own');
    rememberPress();
    pressNote('');
    await browserStore('profiles', 'readwrite', (store) => store.put(ownProfile, 'own')).catch(() => pressNote('色の定義をブラウザーに保存できませんでした。この画面を閉じるまで使えます。'));
  } catch (error) {
    pressNote(error.message);
  }
}

async function writePress() {
  if (loadedProfile !== profile) {
    if (profile === 'bundled') bundledProfile ??= await download(assets.profile, '色の定義');
    await call('profile', { bytes: profile === 'own' ? ownProfile.bytes : bundledProfile });
    loadedProfile = profile;
  }
  return call('pressPdf', { settings: pressSettings() });
}

$('press-open').addEventListener('click', openPress);
$('press-close').addEventListener('click', () => $('press').close());
$('press-marks').addEventListener('change', rememberPress);
$('press-bleed').addEventListener('change', rememberPress);
$('press-profile').addEventListener('change', ({ target }) => {
  // ファイルを選ばずに閉じたときのために、前の選択に戻しておく。
  if (target.value === 'choose') {
    listProfiles(profile);
    return $('press-file').click();
  }
  profile = target.value;
  rememberPress();
});
$('press-file').addEventListener('change', async ({ target }) => {
  const [file] = target.files;
  target.value = '';
  await chooseProfile(file);
});
$('press-save').addEventListener('click', async () => {
  if (!$('press-bleed').checkValidity() || $('press-bleed').value === '') return pressNote('塗り足しは 0〜20 mm の間で、0.5 mm ごとに指定してください。');
  pressNote('');
  $('press-save').disabled = true;
  try {
    const pdf = await makePdf(writePress, '_入稿用');
    if (!pdf) return;
    $('press').close();
    save(pdf);
  } catch (error) {
    pressNote(error.message);
  } finally {
    $('press-save').disabled = false;
  }
});
