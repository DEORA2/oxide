// Answers cookie notices with "no". Runs in every frame before the page's own scripts and leaves nothing behind there.
// Known consent managers get their own button for refusing pressed. An unknown notice is pressed or hidden only when it is
// plainly one. Nothing here ever presses a button that agrees to something.
(() => {
  'use strict'; // also keeps a page from reading this source through a stack trace
  const { off } = __CONFIG__;
  if (!/^https?:$/.test(location.protocol)) return;

  // The page may replace any of these later.
  const { apply } = Reflect;
  const describe = Object.getOwnPropertyDescriptor;
  const getter = (on, name) => { const f = describe(on.prototype, name).get; return (me) => apply(f, me, []); };
  const method = (on, name) => { const f = on.prototype[name]; return (me, ...args) => apply(f, me, args); };
  const store = (() => { try { return sessionStorage; } catch { return null; } })(); // not allowed in every frame
  const { MutationObserver: Watcher, URL, Date, getComputedStyle, requestIdleCallback, setTimeout, clearTimeout, addEventListener, performance, scrollTo } = window;
  const [styleOf, idle, later, cancel, listen] = [getComputedStyle, requestIdleCallback, setTimeout, clearTimeout, addEventListener].map((f) => (...args) => apply(f, window, args));
  const clock = performance.now;
  const now = () => apply(clock, performance, []);
  const [exec, replace, lower, slice] = [method(RegExp, 'exec'), method(String, 'replace'), method(String, 'toLowerCase'), method(String, 'slice')];
  const hit = (re, s) => exec(re, s) !== null;
  const [parentOf, contentOf, shadowOf, targetStyle, textIn, hostOf, idOf, rootOf, bodyOf, stateOf, tagOf] = [getter(Node, 'parentNode'), getter(Node, 'textContent'), getter(Element, 'shadowRoot'), getter(HTMLElement, 'style'),
    getter(HTMLElement, 'innerText'), getter(ShadowRoot, 'host'), getter(Element, 'id'), getter(Document, 'documentElement'), getter(Document, 'body'), getter(Document, 'readyState'), getter(Element, 'localName')];
  const [attr, drop, rectOf, showing, nativeClick, setStyle, closeDialog, closePopover] = [method(Element, 'getAttribute'), method(Element, 'removeAttribute'), method(Element, 'getBoundingClientRect'), method(Element, 'checkVisibility'),
    method(HTMLElement, 'click'), method(CSSStyleDeclaration, 'setProperty'), method(HTMLDialogElement, 'close'), method(HTMLElement, 'hidePopover')];
  const [docAll, docOne, partAll, elAll, docPoint, partPoint, byId, matches] = [method(Document, 'querySelectorAll'), method(Document, 'querySelector'), method(DocumentFragment, 'querySelectorAll'), method(Element, 'querySelectorAll'),
    method(Document, 'elementFromPoint'), method(ShadowRoot, 'elementFromPoint'), method(Document, 'getElementById'), method(Element, 'matches')];
  const [windowOf, sourceOf, dataOf, stopNow] = [getter(HTMLIFrameElement, 'contentWindow'), getter(MessageEvent, 'source'), getter(MessageEvent, 'data'), method(Event, 'stopImmediatePropagation')];
  const own = (o) => { const p = o.constructor.prototype; for (const k of ['get', 'set', 'has', 'add', 'observe', 'disconnect']) if (p[k]) o[k] = p[k]; return o; };
  const framed = self !== top;

  // ---- where it does nothing

  const among = (host) => off.some((h) => host === h || host.endsWith(`.${h}`));
  const hosts = [location.hostname];
  for (const o of location.ancestorOrigins) { try { hosts.push(new URL(o).hostname); } catch { /* a frame without an address */ } }
  if (hosts.some(among)) return;

  // ---- words. Latin ones have to start where a word starts.

  const words = (latin, others) => new RegExp(`(?<!\\p{L})(?:${latin.join('|')})${others ? `|${others}` : ''}`, 'iu');
  const NO = words(['reject', 'decline', 'refuse(?!d)', 'deny', 'disallow', 'disagree', 'opt[ -]out', 'do(?:n.?t| not) (?:accept|agree|allow|consent)', 'without (?:accept|agree|consent|non-?\\s?essential|optional)', 'no,? thank', 'not accept',
    'ablehnen', 'lehne', 'verweiger', 'widersprechen', 'ohne (?:einwilligung|zustimmung|akzeptieren|zuzustimmen)', 'nicht (?:zustimmen|akzeptieren|einverstanden|erlauben)', 'nein,? danke',
    'refuser', 'rejeter', 'sans accepter', 'non,? merci', '[ms].opposer', 'n.accepte pas', 'rechaz', 'denegar', 'sin aceptar', 'no acept', 'no,? gracias', 'rebutja',
    'rifiut', 'nega(?!\\p{L})', 'senza accettare', 'non (?:accett|acconsent)', 'no,? grazie', 'rejeit', 'recus', 'sem aceitar', 'não (?:aceit|concord)', 'não,? obrigad',
    'weiger', 'afwijzen', 'wijs', 'zonder (?:te )?accepteren', 'niet (?:akkoord|accepteren|toestaan)', 'nee,? (?:bedankt|dank)', 'odrzu', 'odm[oó]w', 'odmawiam', 'nie (?:zgadzam|wyrażam|akceptuj|zezwalaj)', 'bez (?:akcept|zgody)',
    'avvisa', 'neka(?!\\p{L})', 'avböj', 'utan att (?:godkänna|acceptera)', 'nej,? tack?', 'afvis', 'afslå', 'uden (?:at acceptere|samtykke)', 'avvis', 'avslå', 'uten (?:å godta|samtykke)', 'nei,? takk',
    'hylkää', 'kieltäydy', 'kiellä', 'en hyväksy', 'älä hyväksy', 'ilman (?:hyväksy|suostumus)', 'odmítn', 'odmítám', 'zamítn', 'nesouhlas', 'odmietn', 'nesúhlas', 'elutasít', 'nem fogad', 'respinge', 'refuz', 'nu accept', 'odbij', 'odbaci', 'zavrni', 'ne prihva',
    'reddet', 'reddediyorum', 'kabul etm[ei]', 'izin verme(?!k)', 'απόρριψη', 'απορρίπτω', 'δεν (?:αποδέχομαι|συμφωνώ)', 'отклон', 'отказ', 'не принима', 'не соглас', 'відхил', 'відмов', 'отхвърл', 'atmesti', 'noraidīt', 'keeldu', 'tolak', 'từ chối'],
  '拒否|拒絶|同意しない|同意せず|許可しない|承諾しない|受け入れない|거부|거절|동의하지|拒绝|拒絕|不同意|不接受|رفض|דחה|דחיית|ปฏิเสธ');
  const NEEDED = ['(?:strictly |technically )?(?:necessary|essential|required|mandatory)', 'notwendig', 'erforderlich', 'essen[tz]iell', 'nécessaire', 'essentiel', 'indispensable', 'necesari', 'esencial', 'imprescindible', 'necessari', 'essenzial', 'tecnici', 'necessári', 'essencia',
    'noodzakelijk', 'functione', 'strikt', 'niezbędn', 'wymagan', 'konieczn', 'nödvändig', 'nødvendig', 'välttämättöm', 'pakollis', 'tarpeellis', 'nezbytn', 'nutn', 'nevyhnutn', 'szükséges', 'necesar', 'nužn', 'neophodn', 'nujn', 'gerekli', 'zorunlu', 'απαραίτητ', 'необходим', 'обязательн', 'необхідн', 'būtin', 'nepieciešam', 'vajalik'];
  const NEED = words(NEEDED, '必要|必須|필수|必需');
  // "Accept non-essential cookies" has the word in it and means the opposite.
  const UNNEEDED = new RegExp(`(?<!\\p{L})(?:non|not|no|nicht|andere als|außer|niet|andere dan|pas|autres que|distint[ao]s? (?:de|a)|divers[ie] da|não|inte|icke|ej|ikke|ei|muut kuin|nie|inne niż|jin[ée] než|iné ako|není|nejsou|nem|nu|nije|nisu|niso|не|не є|μη|μην|δεν|other than|except(?: for)?|beyond)[\\s\u2010-\u2015-]+(?:\\p{L}+[\\s\u2010-\u2015-]+){0,2}(?:${NEEDED.join('|')})|(?:gerekli|zorunlu)\\p{L}* olmayan|[非不無无未비불](?:必要|必須|必需|必须|필수)|(?:必要|必須|必需|필수)(?:で(?:は)?ない|以外|[가이] ?아닌)`, 'iu');
  // What no site needs. "Accept necessary and marketing cookies" is no refusal either.
  const EXTRA = words(['optional', 'opcional', 'opcjonal', 'opzional', 'facultat', 'fakultat', 'freiwillig', 'valgfri', 'valfri', 'volitel', 'nepovin', 'analy', 'anali[tz]', 'statisti', 'marketing', 'advertis', 'werb', 'publicit', 'pubblicit', 'reklam', 'personali[sz]', 'targeting', 'tracking', 'performance', 'leistung', 'functional(?!\\p{L})', 'funktional', 'fonctionnel', 'funcional', 'funzional'], '分析|マーケティング|広告|분석|마케팅|광고|营销|廣告|广告');
  const ONLY = words(['only', 'just', 'nur', 'lediglich', 'ausschließlich', 'uniquement', 'seulement', 'que les', 's[oó]lo', 'solamente', 'únicamente', 'soltanto', 'apenas', 'somente', 'alleen', 'enkel', 'tylko', 'wyłącznie', 'endast', 'bara', 'enbart', 'kun', 'bare', 'vain', 'ainoastaan', 'jen', 'pouze', 'len', 'iba', 'csak', 'doar', 'numai', 'samo',
    'sadece', 'yalnızca', 'μόνο', 'только', 'лише', 'тільки', 'само', 'tik', 'tikai', 'ainult'], 'のみ|だけ|만|仅|僅|只');
  const ALL = words(['all(?!\\p{L})', 'alle[ns]?(?!\\p{L})', 'tou(?:t|s|tes)(?!\\p{L})', 'tod[oa]s?(?!\\p{L})', 'tutt[oi]', 'tudo', 'wszystk', 'alla(?!\\p{L})', 'kaikki', 'vše', 'všetk', 'összes', 'toate', 'sve(?!\\p{L})', 'tüm', 'όλ', 'все', 'всі', 'усі'], 'すべて|全て|全部|모두|전체|所有');
  const YES = words(['accept', 'agree', 'allow', 'consent', 'ok(?:ay)?(?!\\p{L})', 'got it', 'i understand', 'understood', 'continue(?!\\p{L})', 'yes', 'akzept', 'zustimm', 'stimme', 'einverstanden', 'erlaub', 'verstanden', 'ja(?!\\p{L})', 'autoris', 'd.accord', 'j.ai compris', 'compris', 'continuer', 'oui',
    'acept', 'permit', 'entendido', 'de acuerdo', 'accett', 'acconsent', 'ho capito', 'va bene', 'aceit', 'concord', 'entendi', 'akkoord', 'toestaan', 'begrepen', 'akcept', 'zgadzam', 'zezw', 'rozumiem', 'godkänn', 'tillåt', 'förstår', 'jag', 'tillad', 'godkend', 'forstå', 'godta', 'tillat', 'aksepter', 'hyväksy', 'salli', 'selvä',
    'přijm', 'přijím', 'souhlas', 'povol', 'rozumím', 'prija', 'súhlas', 'elfogad', 'rendben', 'prihva', 'slažem', 'sprejm', 'kabul', 'izin ver', 'onayl', 'tamam', 'anladım', 'αποδοχή', 'αποδέχομαι', 'συμφωνώ', 'приня', 'соглас', 'прийня', 'погодж', 'sutinku', 'piekrīt', 'nõustu', 'setuju', 'đồng ý'],
  '同意|許可|承諾|受け入れ|了解|閉じる|동의|허용|확인|接受|允许|允許|我知道|موافق|قبول|אישור|מסכים|ยอมรับ');
  const SAVE = words(['save', 'confirm', 'submit', 'selection', 'selected', 'choices', 'speicher', 'auswahl', 'ausgewählte', 'bestätig', 'enregistrer', 'sauvegarder', 'sélection', 'valider', 'choix', 'guardar', 'selecci', 'salva', 'conferma', 'selezion', 'opslaan', 'bevestig', 'selectie', 'keuze', 'zapisz', 'potwierd', 'wybran',
    'spara', 'bekräfta', 'gem(?!\\p{L})', 'bekræft', 'valgte', 'lagre', 'bekreft', 'tallenna', 'vahvista', 'uložit', 'potvrd', 'vybran', 'mentés', 'salvează', 'kaydet', 'seçim', 'αποθήκευση', 'сохран', 'зберег'], '保存|確認|저장|确认');
  const CHOOSE = words(['(?:cookie |privacy |manage |more |your )*(?:settings|preferences|options|choices)', 'manage', 'customi[sz]e', 'configure', 'learn more', 'more information', '(?:cookie-?|privatsphäre-?)?einstellungen', 'anpassen', 'optionen', 'verwalten', 'param[eé]tr', 'personnaliser', 'gérer', 'en savoir plus', 'configura', 'preferen', 'personali[sz]', 'gestion', 'gestisci', 'ajust', 'impostazioni', 'definições', 'gerir',
    'instellingen', 'aanpassen', 'voorkeuren', 'beheer', 'ustawienia', 'dostosuj', 'zarządzaj', 'inställningar', 'anpassa', 'hantera', 'indstillinger', 'tilpas', 'innstillinger', 'asetukset', 'muokkaa', 'nastavení', 'přizpůsobit', 'nastavenia', 'beállítás', 'setări', 'postavke', 'ayarlar', 'tercih', 'özelleştir', 'ρυθμίσεις', 'настро', 'налашт'], '設定|カスタマイズ|설정|设置|設置|管理');
  const COOKIE = words(['(?:[\\p{L}-]*)cookie', 'ciastecz', 'eväste', 'çerez', 'informa[st]jonskapsl', 'informationskaks?p?sl', 'sušenk', 'süti', 'kolačić', 'piškotk', 'slapuk', 'sīkdat', 'küpsis', 'kakor(?!\\p{L})', 'galletas', 'traceurs', 'куки', 'файл[аиыов]* cookie'], 'クッキー|쿠키|ملفات تعريف');
  const ABOUT = words(['consent', 'privacy', 'we (?:and|use|value)', 'us(?:e|es|ing) (?:of )?(?:[\\p{L}]+ )?cookies', '(?:this|our) (?:web ?)?site', 'website', 'third[- ]part', 'partner', 'analy', 'experience', 'track', 'advertis', 'einwillig', 'zustimm', 'datenschutz', 'verwende', 'nutz(?:t|en|ung)', 'webseite', 'erfahrung', 'utilis', 'confidentialité', 'vie privée', 'partenaire', 'expérience', 'dépos',
    'utiliz', 'usamos', 'privacidad', 'terceros', 'sitio', 'usiamo', 'consenso', 'informativa', 'sito(?!\\p{L})', 'site(?!\\p{L})', 'gebruik', 'toestemming', 'używa', 'korzysta', 'wykorzyst', 'zgod', 'prywatno', 'stron', 'använd', 'samtyck', 'integritet', 'webbplats', 'bruger', 'anvend', 'samtykke', 'privatliv', 'hjemmeside', 'bruker', 'personvern', 'nettsted',
    'käyt', 'suostum', 'tietosuoj', 'sivusto', 'použív', 'využív', 'souhlas', 'soukrom', 'súhlas', 'stránk', 'használ', 'hozzájárul', 'adatvéd', 'folosi', 'consimț', 'confidenț', 'koristi', 'privol', 'privatnost', 'uporablja', 'kullan', 'onay', 'gizlilik', 'χρησιμοποι', 'συγκατάθεσ', 'απορρήτ', 'использ', 'соглас', 'конфиденц', 'використ', 'згод', 'naudoja', 'izmanto', 'kasuta'],
  '使用|利用|同意|プライバシー|サイト|사용|동의|개인정보|사이트|隐私|隱私|网站|網站|نستخدم');
  const PRIVACY = words(['(?:value|respect|about) your privacy', 'personal data', 'store (?:and/or|and|or) access', 'personenbezogene', 'privatsphäre', 'données personnelles', 'vie privée', 'datos personales', 'dati personali', 'dados pessoais', 'persoonsgegevens', 'dan(?:e|ych) osobow', 'personuppgifter', 'personoplysninger', 'personopplysninger', 'henkilötie', 'osobní', 'kişisel veri'], '個人情報|个人信息');
  // What a box may be about even though it says "cookie": paying, being old enough, or baking.
  const PAY = words(['subscribe', 'subscription', 'abonnement', 'abonnier', 's?.?abonner', '(?:pur-?)?abo(?!\\p{L})', 'suscr[ií]b', 'suscripci', 'abbonat', 'abbonamento', 'abbonarsi', 'assina', 'abonneer', 'subskry', 'prenumer', 'tilaa', 'předplat', 'ad-free', 'werbefrei', 'sans pub', 'per month', 'pro monat', 'par mois', 'al mese?'], '[€£$] ?\\d|\\d ?€|有料|購読');
  const OTHER = words(['(?:16|18|19|20|21) ?(?:\\+|or older|years|jahre|ans|años|anni|anos|jaar|lat|år|vuot|let|yaş)', 'legal (?:age|drinking)', 'old enough', 'volljährig', 'majeure?(?!\\p{L})', 'mayor(?:es)? de edad', 'maggiorenn', 'maior de idade', 'pełnoletn', '(?:add|added) to (?:your )?(?:cart|basket|bag)', 'your (?:cart|basket|bag|order)', 'warenkorb', 'panier', 'carrito', 'carrello',
    'recipe', 'rezept', 'recette', 'receta', 'ricett', 'receita', 'recept(?!\\p{L})', 'dough', 'flour', 'bak(?:e|ed|ery|ing)(?!\\p{L})', 'chocolate'], '18歳|成人向|レシピ|カート');
  const TITLE = /^(?:\d+[.)]|how |what |why |which |when |wie |was |warum |comment |pourquoi |quels? |cómo |qué |come |cosa |como |o que |hoe |wat |jak |co to|hur |vad |hvordan |hva[d ]|miten |mitä )|\?$/i;

  // ---- looking

  const trees = own(new WeakMap()); // element → what was found in which look around
  let look = 0;
  /** The shadow trees in and under an element, which may lie in each other. */
  const treesOf = (root) => {
    const known = trees.get(root);
    if (known?.look === look) return known.list;
    const out = [];
    const mine = shadowOf(root);
    if (mine) out[0] = mine;
    let left = 4000; // elements to look at
    const search = (list) => { for (let i = 0; i < list.length && left > 0 && out.length < 30; i++, left--) { const t = shadowOf(list[i]); if (t) out[out.length] = t; } };
    search(elAll(root, '*'));
    for (let i = 0; i < out.length; i++) search(partAll(out[i], '*'));
    trees.set(root, { look, list: out });
    return out;
  };
  const all = (root, sel) => { // looks into shadow trees as well, but not those of the whole document
    const out = [];
    const take = (l) => { for (let i = 0; i < l.length; i++) out[out.length] = l[i]; };
    if (!sel) return out;
    if (root === document) { take(docAll(document, sel)); return out; }
    take(elAll(root, sel));
    const inner = treesOf(root);
    for (let i = 0; i < inner.length; i++) take(partAll(inner[i], sel));
    return out;
  };
  const clean = (s) => slice(replace(replace(s || '', /[\s\u00ad\u200b]+/g, ' '), /^ | $/g, ''), 0, 6000);
  const raw = (el) => { try { return textIn(el); } catch { return contentOf(el); } };
  const textOf = (el) => {
    let s = raw(el);
    const inner = treesOf(el);
    for (let t = 0; t < inner.length; t++) { const kids = partAll(inner[t], ':host > :not(style,script)'); for (let i = 0; i < kids.length; i++) s += ` ${raw(kids[i])}`; }
    return clean(s);
  };
  /** Long enough to explain something. "Cookie settings" on a button that is always there is not a notice. */
  const speaks = (s) => s.length >= 35 || (s.length >= 14 && hit(/[\u3040-\u30ff\u4e00-\u9fff\uac00-\ud7af]/, s));
  const VISIBLE = { visibilityProperty: true };
  const visible = (el) => { if (!showing(el, VISIBLE)) return false; const r = rectOf(el); return r.width > 1 && r.height > 1; };
  const inView = (el) => { if (!visible(el)) return false; const r = rectOf(el); return r.right > 4 && r.bottom > 4 && r.left < innerWidth - 4 && r.top < innerHeight - 4; };
  const BUTTONS = 'button,a,[role="button"],input[type="button"],input[type="submit"],[tabindex="0"]';
  const labelOf = (el) => clean(raw(el)) || clean(attr(el, 'aria-label')) || clean(attr(el, 'value')) || clean(attr(el, 'title'));
  /** Whether a label refuses ('no') or agrees ('yes'). */
  const kind = (t) => {
    if (!t || t.length > 80 || hit(PAY, t)) return '';
    if (hit(NO, t)) return 'no';
    const yes = hit(YES, t);
    if (hit(NEED, t) && !hit(UNNEEDED, t) && !hit(EXTRA, t) && (hit(ONLY, t) || (yes && !hit(ALL, t)))) return 'no';
    return yes ? 'yes' : '';
  };
  /** Whether pressing a link stays on the page. */
  const stays = (el) => {
    if (tagOf(el) !== 'a') return true;
    const to = attr(el, 'href');
    if (!to || hit(/^(#|javascript:)/i, to)) return !to || to.length < 2 || to[0] !== '#' || !byId(document, slice(to, 1));
    return false;
  };
  const shown = (root) => {
    if (inView(root)) return true;
    const list = all(root, BUTTONS);
    for (let i = 0; i < list.length && i < 200; i++) if (inView(list[i])) return true; // a hidden list of languages may come first
    return false;
  };

  // ---- acting

  const pressed = own(new WeakSet());
  const MARK = 'n-seen';
  // A page that loads itself anew after an answer and asks again would go round for ever.
  let again = false;
  try { again = Date.now() - store.getItem(MARK) < 30000; store.removeItem(MARK); } catch { /* no storage in this frame */ }
  const press = (el) => {
    pressed.add(el);
    try { store.setItem(MARK, Date.now()); later(() => { try { store.removeItem(MARK); } catch { /* gone */ } }, 9000); } catch { /* as above */ }
    nativeClick(el);
  };
  const put = (el, name, value) => setStyle(targetStyle(el), name, value, 'important');
  const floats = (el) => {
    const { position } = styleOf(el);
    return position === 'fixed' || position === 'sticky' || matches(el, 'dialog[open],[role="dialog"],[role="alertdialog"],[aria-modal="true"],:popover-open');
  };
  const MEDIA = 'img,video,audio,canvas,iframe,input,textarea,article,main,nav,form';
  const outwards = (el) => { const p = parentOf(el); return p?.nodeType === 11 ? hostOf(p) : p?.nodeType === 1 ? p : null; };
  /** The outermost element that floats and holds nothing but the notice: its backdrop usually sits in there too. */
  const whole = (el) => {
    let found = el;
    const [length, things] = [contentOf(el).length, all(el, MEDIA).length];
    for (let p = outwards(el), i = 0; p && i < 12 && p !== bodyOf(document) && p !== rootOf(document); p = outwards(p), i++) {
      if (hit(/^_*(app|root|next|nuxt|main|page|content|wrapper|site)/i, idOf(p)) || contentOf(p).length > length + 60 || all(p, MEDIA).length > things) break;
      if (floats(p)) found = p;
    }
    return found;
  };
  const gone = [];
  const vanish = (el) => {
    for (const d of [el, ...all(el, 'dialog[open]')]) { try { closeDialog(d); } catch { /* not a dialog */ } }
    try { closePopover(el); } catch { /* not a popover */ }
    put(el, 'display', 'none');
    gone[gone.length] = el;
  };
  // Places in the window where a notice may lie: the middle first, then the edges and the rest.
  const POINTS = [[0.5, 0.5], [0.5, 0.95], [0.08, 0.93], [0.92, 0.93], [0.5, 0.05], [0.08, 0.08], [0.92, 0.08], [0.5, 0.2], [0.5, 0.35], [0.5, 0.65], [0.25, 0.8], [0.75, 0.8]];
  const at = (i) => {
    const [x, y] = [POINTS[i][0] * innerWidth, POINTS[i][1] * innerHeight];
    let el = docPoint(document, x, y);
    for (let r; el && (r = shadowOf(el));) { const inner = partPoint(r, x, y); if (!inner || inner === el) break; el = inner; }
    return el;
  };
  const covers = (el, share) => { const r = rectOf(el); return r.width >= innerWidth * share && r.height >= innerHeight * share; };
  /** Takes away sheets with nothing on them that were laid over the page together with the notice. */
  const clearSheets = () => {
    for (let i = 0; i < 6; i++) {
      const el = at(i % 2 ? 6 : 0);
      if (!el || el === bodyOf(document) || el === rootOf(document) || !covers(el, 0.9)) continue;
      const s = styleOf(el);
      if ((s.position !== 'fixed' && s.position !== 'absolute') || clean(contentOf(el)) || all(el, MEDIA).length || matches(el, MEDIA)) continue;
      if (hit(/^rgba\(.*, 0?\.\d+\)$|^(?:color|oklab|oklch|lab)\(.*\/ 0?\.\d+\)$/, s.backgroundColor) || +s.opacity < 1 || (s.backdropFilter || 'none') !== 'none') vanish(el);
    }
  };
  const locks = (el) => { const s = styleOf(el); return hit(/^(hidden|clip)$/, s.overflowY) || (el !== rootOf(document) && s.position === 'fixed'); };
  let lockedAt = 0; // since when the page cannot be scrolled
  let noticed = 0; // when the first notice was seen
  let loosened = 0;
  const loosen = () => {
    const [root, body] = [rootOf(document), bodyOf(document)];
    if (!body || loosened > 5 || (lockedAt && noticed - lockedAt > 1000)) return; // locked long before: that is how the page is made
    if (!locks(root) && !locks(body)) return;
    if (Math.max(root.scrollHeight, body.scrollHeight) <= innerHeight + 40) return;
    for (let el = at(0); el && el !== body; el = outwards(el)) if (floats(el) && covers(el, 0.4)) return; // something else is open
    loosened++;
    const y = -parseFloat(styleOf(body).top) || 0;
    for (const el of [root, body]) {
      if (!locks(el)) continue;
      put(el, 'overflow-y', 'visible');
      if (el === body && styleOf(el).position === 'fixed') { put(el, 'position', 'static'); if (y > 0) apply(scrollTo, window, [0, y]); }
    }
    const inert = all(document, 'body > [inert]');
    for (let i = 0; i < inert.length; i++) drop(inert[i], 'inert');
  };
  const hide = (el) => { vanish(whole(el)); clearSheets(); loosen(); ask(400); };

  // A frame cannot take itself off the page around it. This is said to the same script there, which is the first to
  // listen and lets nobody else hear it.
  const WORD = 'n:';
  const { parent } = window;
  const post = parent.postMessage;
  const tell = (what) => { try { apply(post, parent, [WORD + what, '*']); } catch { /* it is gone */ } };

  // ---- consent managers: [notice, refuse, settings, save, script call, what else to hide, the only sites that have it]

  const KNOWN = [
    ['#onetrust-banner-sdk,#onetrust-pc-sdk', '#onetrust-reject-all-handler,.ot-pc-refuse-all-handler', '#onetrust-pc-btn-handler', '.save-preference-btn-handler', () => window.OneTrust.RejectAll(), '.onetrust-pc-dark-filter,#onetrust-consent-sdk'],
    ['#CybotCookiebotDialog', '#CybotCookiebotDialogBodyButtonDecline,#CybotCookiebotDialogBodyLevelButtonLevelOptinDeclineAll', '#CybotCookiebotDialogBodyLevelButtonCustomize', '#CybotCookiebotDialogBodyLevelButtonLevelOptinAllowallSelection', () => window.Cookiebot.submitCustomConsent(false, false, false), '#CybotCookiebotDialogBodyUnderlay'],
    ['#didomi-notice,#didomi-popup,.didomi-popup-container', '#didomi-notice-disagree-button,.didomi-continue-without-agreeing', '#didomi-notice-learn-more-button', '', () => window.Didomi.setUserDisagreeToAll(), '#didomi-host'],
    ['#usercentrics-root,#usercentrics-cmp-ui,#uc-center-container', '[data-testid="uc-deny-all-button"],button#deny,.uc-deny-button', '[data-testid="uc-more-button"],[data-testid="uc-customize-button"],button#more', '[data-testid="uc-save-button"],button#save', () => { const u = window.UC_UI || window.__ucCmp; u.denyAllConsents(); u.closeCMP?.(); }],
    ['.qc-cmp2-container,.qc-cmp-ui-container', '#disagree-btn,.qc-cmp2-close-link', '#more-options-btn', '', null, '#qc-cmp2-container,.qc-cmp-cleanslate'],
    ['#truste-consent-track,#trustarc-banner-container,#consent_blackbar,.truste_box_overlay', '#truste-consent-required,.trustarc-declineall-btn,.truste-consent-required', '#truste-show-consent', '', null, '.truste_overlay,.truste_box_overlay,.trustarc-banner-overlay'],
    ['.osano-cm-window,.osano-cm-dialog', '.osano-cm-denyAll,.osano-cm-deny,.osano-cm-button--type_denyAll', '.osano-cm-manage', '.osano-cm-save', null],
    ['.cc-window.cc-banner,.cc-window.cc-floating', '.cc-deny,.cc-DENY', '', '', null],
    ['.cky-consent-container,.cky-modal', '.cky-btn-reject', '.cky-btn-customize', '.cky-btn-preferences', () => window.performBannerAction('reject'), '.cky-overlay'],
    ['#cookie-law-info-bar,#cliSettingsPopup', '#cookie_action_close_header_reject,.wt-cli-reject-btn,[data-cli_action="reject"]', '.cli_settings_button', '#wt-cli-privacy-save-btn', null, '.cli-popupbar-overlay,.cli-modal-backdrop'],
    ['.cmplz-cookiebanner', '.cmplz-deny', '.cmplz-view-preferences', '.cmplz-save-preferences', () => window.cmplz_deny_all(), '.cmplz-soft-cookiewall'],
    ['#iubenda-cs-banner', '.iubenda-cs-reject-btn,.iubenda-cs-close-btn', '.iubenda-cs-customize-btn', '#iubFooterBtn', () => window._iub.cs.api.rejectAll()],
    ['.klaro .cookie-notice,.klaro .cookie-modal', '.cn-decline,.cm-btn-decline', '.cn-learn-more', '.cm-btn-accept:not(.cm-btn-accept-all)', () => { const m = window.klaro.getManager(); m.changeAll(false); m.saveAndApplyConsents('decline'); }],
    ['#BorlabsCookieBoxWrap,#BorlabsCookieBox,.brlbs-cmpnt-dialog', '[data-cookie-refuse],._brlbs-refuse-btn a,.brlbs-btn-accept-only-essential', '[data-cookie-individual],.brlbs-btn-individual-settings', '#CookiePrefSave,.brlbs-btn-save', null],
    ['.fc-consent-root', '.fc-cta-do-not-consent', '.fc-cta-manage-options', '.fc-confirm-choices', null],
    ['#termly-code-snippet-support,#termly-code-snippet-support-banner', '[data-tid="banner-decline"],.t-declineButton', '[data-tid="banner-preferences"],.t-preference-button', '[data-tid="preferences-save"]', null],
    ['#axeptio_overlay,.axeptio_mount', '#axeptio_btn_dismiss,[data-testid="axeptio_btn_dismiss"]', '#axeptio_btn_configure', '', null],
    ['#tarteaucitronAlertBig,#tarteaucitron', '#tarteaucitronAllDenied2,#tarteaucitronAllDenied,.tarteaucitronDenyAll', '#tarteaucitronCloseAlert', '#tarteaucitronSaveButton', () => { const u = window.tarteaucitron.userInterface; u.respondAll(false); u.closeAlert(); }, '#tarteaucitronBack'],
    ['#cookie-notice,#hu.hu-visible', '#cn-refuse-cookie,[data-cookie-set="refuse"]', '', '', null],
    ['#cookiefirst-root,.cookiefirst-root', '[data-cookiefirst-action="reject"]', '[data-cookiefirst-action="adjust"]', '[data-cookiefirst-action="save"]', null],
    ['#cookiescript_injected,#cookiescript_injected_wrapper', '#cookiescript_reject', '#cookiescript_manage', '#cookiescript_save', () => window.CookieScript.instance.rejectAllAction(), '#cookiescript_injected_background'],
    ['#cmpbox,#cmpwrapper', '.cmpboxbtnno,#cmpbntnotxt,.cmptxt_btn_no', '.cmpboxbtncustom,#cmpbntcustomtxt', '.cmpboxbtnsave,#cmpbntsavetxt', () => window.__cmp('setConsent', 0), '#cmpbox2'],
    ['#ccc-notify,#ccc-module,#ccc-content', '#ccc-notify-reject,#ccc-reject-settings,.ccc-reject-button', '.ccc-notify-link', '#ccc-dismiss-button', null, '#ccc-overlay'],
    ['#_evidon_banner,#_evidon-banner', '#_evidon-decline-button,#_evidon-barrier-declinebutton', '#_evidon-option-button', '', null, '#_evidon-background,#_evidon-barrier-wrapper'],
    ['#ketch-banner,#ketch-consent-banner,#ketch-modal,#ketch-preferences', '#ketch-banner-button-secondary', '#ketch-banner-button-tertiary', '', null, '#lanyard_root'],
    ['#sd-cmp', '', '', '', null],
    ['[role="dialog"]:has(#W0wltc)', '#W0wltc', '', '', null, '#xe7COe,#CXQnmb', /(^|\.)google\./],
    ['ytd-consent-bump-v2-lightbox,ytm-consent-bump-v2-renderer', '.eom-buttons ytd-button-renderer:first-child button', '', '', null, 'tp-yt-iron-overlay-backdrop', /(^|\.)youtube\./],
    ['#sp-cc', '#sp-cc-rejectall-link', '', '', null],
    ['reddit-cookie-banner,shreddit-cookie-banner,#data-protection-consent-dialog', '#reject-nonessential-cookies-button button', '', '', null, '', /(^|\.)reddit\./],
    ['#coiOverlay,#cookie-information-template-wrapper', '#declineButton,[onclick*="declineAllCategories"]', '', '', () => window.CookieInformation.declineAllCategories()],
    ['#shopify-pc__banner', '#shopify-pc__banner__btn-decline', '#shopify-pc__banner__btn-manage-prefs', '', null],
    ['[data-hook="consent-banner-root"]', '[data-hook="consent-banner-decline-all-button"]', '', '', null],
    ['.sqs-cookie-banner-v2', '.sqs-cookie-banner-v2-deny', '', '', null],
    ['#hs-eu-cookie-confirmation,#hs-banner-parent', '#hs-eu-decline-button,#hs-banner-decline-button', '#hs-eu-cookie-settings-button', '', null],
    ['#cc-main .cm,#cc-main .pm,#cc_div #cm,#cc_div #s-cnt', '[data-role="necessary"],#c-s-bn[data-cc="accept-necessary"],#s-rall-bn', '[data-role="show"],#c-s-bn', '[data-role="save"],#s-sv-bn', null],
    ['.ch2-container,.ch2-dialog', '.ch2-deny-all-btn', '.ch2-open-settings-btn', '.ch2-save-settings-btn', () => window.cookiehub.denyAll(), '.ch2-dialog-backdrop'],
    ['#moove_gdpr_cookie_info_bar,#moove_gdpr_cookie_modal', '.moove-gdpr-infobar-reject-btn,.moove-gdpr-modal-reject-all', '.change-settings-button', '.moove-gdpr-modal-save-settings', null],
    ['#tc-privacy-wrapper,#privacy-overlay', '[data-tc-privacy="cookie-banner::optout"]', '', '', null],
    ['#ppms_cm_popup_overlay,.ppms_cm_popup_overlay', '#ppms_cm_reject-all,.ppms_cm_reject-all', '', '#ppms_cm_save-choices', null],
    ['#ensNotifyBanner,#ensModalWrapper', '#ensRejectAll,.ensRejectAll,#ensCall', '', '', null, '#ensBannerBG'],
    ['.artdeco-global-alert[type="COOKIE_CONSENT"]', '[action-type="DENY"]', '', '', null, '', /(^|\.)linkedin\./],
    ['[data-testid="cookie-policy-manage-dialog"],[data-testid="cookie-policy-dialog"]', '[data-cookiebanner="accept_only_essential_button"]', '', '', null, '', /(^|\.)(facebook|instagram|messenger)\./],
    ['tiktok-cookie-banner', '', '', '', null, '', /(^|\.)tiktok\./],
    ['#wcpConsentBannerCtrl', '', '', '', null],
    ['#gdpr-banner', '#gdpr-banner-decline', '', '', null],
    ['#ccpaCookieBanner,#gdprCookieBanner', '#bannerDeclineButton', '', '', null],
    ['#ez-cookie-dialog-wrapper', '#ez-reject-all', '#ez-manage-settings', '#ez-save-settings', null],
    ['#sliding-popup,.eu-cookie-compliance-banner', '.decline-button,.eu-cookie-compliance-reject-button', '', '.eu-cookie-compliance-save-preferences-button', null],
    ['.cf_consent-container,#cf_modal_container', '#cf_consent-buttons__reject-all', '', '', null],
    ['#gdpr-cookie-consent-bar', '#cookie_action_reject', '#cookie_action_settings', '#cookie_action_save', null],
    ['#ccm-widget,.ccm-root .ccm-widget', '.ccm--decline-cookies', '', '.ccm--save-settings', null],
    ['.govuk-cookie-banner', '[data-reject-cookies],button[value="reject"]', '', '', null],
    ['#silktide-wrapper,#silktide-banner', '.reject-all', '.preferences', '', null, '#silktide-backdrop'],
    ['#cookiePrefPopup', '#rejectAllButton', '', '', null],
  ].filter((r) => !r[6] || r[6].test(location.hostname));
  const { hostname } = location;
  const page = hit(/^consent\.(google|youtube|yahoo)\.[a-z.]+$/, hostname); // the notice is all there is
  const CONSENT = /consent|gdpr|privacy-mgmt|privacy-center|trustarc|cookie-?(?:consent|banner|notice|law|settings|wall)|sp_message|\bcmp\b/i;
  if (page) KNOWN.push(['body', 'form:has(input[name="set_eom"][value="true"]) button,button.reject-all,button[name="reject"]', '', '', null]);
  else if (framed && (CONSENT.test(location.href) || CONSENT.test(window.name))) {
    KNOWN.length = 0;
    KNOWN.push(['body', '.sp_choice_type_13,.sp_choice_type_REJECT_ALL,.rejectAll,.declineAllButtonLower,.pdynamicbutton .required', '.sp_choice_type_12', '.sp_choice_type_SAVE_AND_EXIT,.pdynamicbutton .submit', null]);
  }
  // Most of them have a name of their own, which the engine finds without going through the page.
  const NAMES = KNOWN.map((r) => r[0].split(',').map((s) => /^#([\w-]+)/.exec(s)?.[1]).filter(Boolean));
  const REST = KNOWN.map((r) => r[0].split(',').filter((s) => s[0] !== '#').join(','));
  const RESTS = REST.filter(Boolean).join(',');
  const SECRET = 'input[type="password"],input[type="email"],input[type="tel"],[autocomplete^="cc-"]';

  const states = [];
  const usable = (el) => visible(el) && !pressed.has(el) && !matches(el, ':disabled,[aria-disabled="true"]');
  const pick = (roots, sel, fits) => {
    for (let i = 0; i < roots.length; i++) {
      const list = all(roots[i], sel);
      for (let j = 0; j < list.length && j < 300; j++) if (usable(list[j]) && fits(labelOf(list[j]), list[j])) return list[j];
    }
    return null;
  };
  const notYes = (t) => kind(t) !== 'yes';
  const saves = (t) => notYes(t) || (hit(SAVE, t) && !hit(ALL, t));
  const SWITCH = 'input[type="checkbox"],[role="switch"],[role="checkbox"]';
  const ON = 'input[type="checkbox"]:checked:not(:disabled),[role="switch"][aria-checked="true"]:not([aria-disabled="true"],:disabled),[role="checkbox"][aria-checked="true"]:not([aria-disabled="true"])';
  /** What is written on and around a switch. Only its own words count: text around several of its kind says nothing about one of them. */
  const wordsOf = (el, root, alike) => {
    const id = idOf(el);
    let s = `${replace(`${id} ${attr(el, 'name')} ${attr(el, 'value')}`, /[_-]/g, ' ')} ${attr(el, 'aria-label')}`;
    const by = attr(el, 'aria-labelledby');
    const labels = id || by ? all(root, 'label,[id]') : [];
    for (let i = 0; i < labels.length && i < 2000; i++) if (id && attr(labels[i], 'for') === id || by && idOf(labels[i]) === by) s += ` ${slice(clean(contentOf(labels[i])), 0, 120)}`;
    for (let p = parentOf(el), n = 0; n < 3 && p?.nodeType === 1 && elAll(p, alike).length === 1; p = parentOf(p), n++) {
      const near = clean(contentOf(p));
      if (near) { s += ` ${slice(near, 0, 120)}`; break; }
    }
    return s;
  };
  /** Whether it is about what the site cannot do without. */
  const vital = (s) => hit(NEED, s) && !hit(UNNEEDED, s) && !hit(/functione/i, s); // in Dutch a word for "only what is needed" on buttons, but a kind of its own among switches
  const needed = (el, root) => vital(wordsOf(el, root, SWITCH));
  const RADIO = 'input[type="radio"],[role="radio"],[aria-pressed]';
  const CHOSEN = 'input[type="radio"]:checked:not(:disabled),[role="radio"][aria-checked="true"],[aria-pressed="true"]';
  const OFF = words(['off', 'no(?!\\p{L})', 'not allowed', 'false', 'aus(?!\\p{L})', 'nein', 'inaktiv', 'non(?!\\p{L})', 'désactiv', 'desactiv', 'disattiv', 'uit(?!\\p{L})', 'nee(?!\\p{L})', 'nie(?!\\p{L})', 'nej', 'nei(?!\\p{L})', 'av(?!\\p{L})', 'fra(?!\\p{L})'], 'オフ|いいえ|아니|끔|关闭|關閉|否');
  /** Whether a choice between several was made for the user that does not plainly say no. This script leaves those alone. */
  const chosen = (roots) => {
    for (let i = 0; i < roots.length; i++) {
      const list = all(roots[i], CHOSEN);
      for (let j = 0; j < list.length && j < 60; j++) {
        const s = `${wordsOf(list[j], roots[i], RADIO)} ${tagOf(list[j]) === 'input' ? '' : slice(labelOf(list[j]), 0, 120)}`;
        if (!hit(NO, s) && !hit(OFF, s) && !vital(s)) return true;
      }
    }
    return false;
  };
  /** What is on and could be off. */
  const stillOn = (roots) => {
    const out = [];
    for (let i = 0; i < roots.length; i++) {
      const list = all(roots[i], ON);
      for (let j = 0; j < list.length && j < 60; j++) if (!needed(list[j], roots[i])) out[out.length] = list[j];
    }
    return out;
  };
  /** Turns off everything that is on in a settings panel, apart from what the site calls necessary. */
  const switchOff = (roots) => {
    const list = stillOn(roots);
    let any = false;
    for (let i = 0; i < list.length; i++) {
      if (pressed.has(list[i])) continue;
      pressed.add(list[i]);
      nativeClick(list[i]);
      any = true;
    }
    return any;
  };
  /** Takes the next step with a known notice. True while there is something to see of it. */
  const handle = (i, t) => {
    const [sel, no, more, save, script, rest] = KNOWN[i];
    const found = all(document, sel);
    if (!found.length) return false;
    const roots = [];
    for (let j = 0; j < found.length; j++) { follow(found[j]); if (shown(found[j])) roots[roots.length] = found[j]; }
    const st = (states[i] ||= { since: t, at: -1e9, tries: 0, asked: again, opened: false, saved: false, done: again && !page, stay: false });
    if (!roots.length) {
      if (st.tries && !st.done) { st.done = true; finish(); }
      if (!st.done) ask(900); // it may be filled in a way that nothing tells
      return false;
    }
    if (st.stay) return true;
    noticed ||= t;
    if (st.done) {
      if (t - touched < 1500) { st.stay = true; return true; } // opened again by the user
      if (framed && sel === 'body' || page) return true;
      for (const el of [...roots, ...all(document, rest)]) vanish(el);
      clearSheets();
      loosen();
      return true;
    }
    if (t - st.at < 700) { ask(720 - (t - st.at)); return true; }
    if (page && again) { st.stay = true; return true; }
    const text = roots.map(textOf).join(' ');
    if (!speaks(text) || !hit(COOKIE, text) && !hit(ABOUT, text) || all(roots[0], SECRET).length) { ask(600); return true; }

    const act = (el) => { st.at = t; st.tries++; ask(720); if (el) press(el); return true; };
    const button = pick(roots, no, notYes) || pick(roots, BUTTONS, (l, el) => kind(l) === 'no' && !hit(TITLE, l) && stays(el));
    if (button) {
      act(button);
      if (framed && sel === 'body') { st.done = true; tell('gone'); finish(); }
      return true;
    }
    if (hit(PAY, text)) { st.stay = true; if (framed) tell('stay'); return true; } // pay or agree: that is for the user to decide
    if (t - st.since < 450) { ask(200); return true; } // its buttons may still be on the way
    if (script && !st.asked) {
      st.asked = true;
      try { script(); return act(); } catch { /* not there, or another version */ }
    }
    if (!st.opened) {
      st.opened = true;
      const el = pick(roots, more, notYes) || pick(roots, BUTTONS, (l, b) => l.length < 50 && notYes(l) && hit(CHOOSE, l) && stays(b));
      if (el) { st.since = t; return act(el); }
    } else if (!st.saved) {
      const el = pick(roots, save, saves) || pick(roots, BUTTONS, (l, b) => l.length < 50 && hit(SAVE, l) && saves(l) && stays(b));
      if (el && switchOff(roots)) { ask(80); return true; } // some pages need a moment to show it
      // Saving with one of them on would agree to it. Then the notice is only hidden.
      if (el && !stillOn(roots).length && !chosen(roots)) {
        st.saved = true;
        act(el);
        if (framed && sel === 'body') { st.done = true; tell('gone'); }
        return true;
      }
    }
    if (t - st.since < 1500) { ask(400); return true; }
    if (page) { st.stay = true; return true; }
    st.done = true;
    if (framed && sel === 'body') tell('hide');
    else { const others = all(document, rest); for (let j = 0; j < others.length; j++) vanish(others[j]); for (let j = 0; j < roots.length; j++) hide(roots[j]); }
    finish();
    return true;
  };

  // ---- notices in frames of other sites

  const FRAMES = 'iframe[id^="sp_message_iframe"],iframe[title*="consent" i],iframe[src*="consent" i],iframe[name*="consent" i],iframe[id*="consent" i],iframe[src*="privacy-mgmt"],iframe[src*="gdpr" i],iframe[src*="cookie-" i],iframe[id*="cookie" i],iframe[title*="cookie" i]';
  const spoken = own(new WeakMap()); // window → what the frame said last
  const firstSeen = own(new WeakMap());
  const holderOf = (f) => { for (let p = f, i = 0; p && i < 12 && p !== bodyOf(document); p = outwards(p), i++) if (floats(p)) return p; return null; };
  const frames = (t) => {
    let open = false;
    const list = all(document, 'iframe');
    for (let i = 0; i < list.length && i < 200; i++) {
      const f = list[i];
      if (!matches(f, FRAMES) || !inView(f)) continue;
      const holder = holderOf(f);
      const said = spoken.get(windowOf(f));
      if (!holder || said?.what === 'stay' || (!said && !hit(CONSENT, `${attr(f, 'src')} ${attr(f, 'title')} ${attr(f, 'id')} ${attr(f, 'name')}`))) continue;
      open = true;
      noticed ||= t;
      if (!firstSeen.has(f)) firstSeen.set(f, t);
      // Without a word from inside, which a frame that may not run scripts cannot give, it is hidden after a while.
      const wait = said?.what === 'hide' ? 0 : said ? said.at + 1500 - t : firstSeen.get(f) + 6000 - t;
      if (wait > 0) ask(wait + 20); else { hide(holder); finish(); }
    }
    return open;
  };
  listen('message', (e) => {
    try {
      const what = dataOf(e);
      if (typeof what !== 'string' || !hit(/^n:(hide|gone|stay)$/, what)) return;
      stopNow(e);
      const from = sourceOf(e);
      if (from) spoken.set(from, { what: slice(what, 2), at: now() });
      ask(what === 'n:gone' ? 1520 : 0);
    } catch { /* not for this script */ }
  }, true);

  // ---- notices nobody knows

  const FIELDS = `${SECRET},input[type="search"],input[type="text"],input[type="number"],input[type="date"],input:not([type]),textarea,main,article,nav,video,audio,canvas,[role="main"],[role="search"],[role="navigation"],[role="log"]`;
  const judged = own(new WeakMap()); // element → length of its text when it was judged
  let strange = 0;
  /** The button to press, or true when it is a notice without one, or false. */
  const judge = (el) => {
    let size = contentOf(el).length;
    if (size < 15) size += treesOf(el).length && textOf(el).length; // all of it may lie in shadow trees
    if (size < 15 || size > 9000 || judged.get(el) === size) return false;
    judged.set(el, size);
    const text = textOf(el);
    if (!speaks(text) || text.length > 1800 || hit(PAY, text) || hit(OTHER, text) || all(el, FIELDS).length) return false;
    const [about, vague] = [hit(COOKIE, text) && hit(ABOUT, text), hit(PRIVACY, text)];
    if (!about && !vague) return false;
    let [yes, no, close, choose, count] = [null, null, null, null, 0];
    const list = all(el, BUTTONS);
    for (let i = 0; i < list.length; i++) {
      const b = list[i];
      if (!visible(b)) continue;
      if (++count > 16) return false;
      const label = labelOf(b);
      if (!stays(b) || hit(TITLE, label) || label.length > 60) continue;
      const k = kind(label);
      if (k === 'no') no ||= b;
      else if (k === 'yes') yes ||= b;
      else if (hit(CHOOSE, label)) choose ||= b;
      else if (label.length < 3 || hit(/^(close|dismiss|schlie|fermer|cerrar|chiudi|fechar|sluit|zamkn|stäng|luk|sulje|zavř|kapat)/i, label)) close ||= b;
    }
    if (about ? !(yes || no || close || choose) : !(yes && (no || choose))) return false;
    return no || true;
  };
  let touched = -1e9; // when the user last pressed something
  for (const name of ['pointerdown', 'keydown']) listen(name, (e) => { if (e.isTrusted) touched = now(); }, true);
  const theirs = own(new WeakSet()); // boxes that came right after that: the user asked for them
  const strangers = (t) => {
    if (strange > 8 || innerWidth < 200 || innerHeight < 100) return;
    const dialogs = all(document, '[role="dialog"],[role="alertdialog"],[aria-modal="true"],dialog[open]');
    for (let i = 0; i < POINTS.length + Math.min(dialogs.length, 8); i++) {
      const open = dialogs[i - POINTS.length];
      if (open && !inView(open)) continue;
      for (let el = open || at(i), n = 0; el && n < 40 && el !== bodyOf(document) && el !== rootOf(document); el = outwards(el), n++) {
        if (!floats(el)) continue;
        const verdict = !theirs.has(el) && judge(el);
        if (!verdict) continue;
        if (t - touched < 1500) { theirs.add(el); continue; }
        noticed ||= t;
        strange++;
        // One press for the whole page. What is still there afterwards, or comes back, is hidden.
        if (verdict !== true && strange === 1 && !again && !pressed.has(verdict)) {
          press(verdict);
          later(() => { try { if (inView(el)) hide(el); finish(); } catch { /* gone */ } }, 900);
        } else { hide(el); finish(); }
        return;
      }
    }
  };

  // ---- when to look

  const born = now();
  let end = born + 15000;
  let [gap, timer, due, over, early] = [100, 0, 0, false, true];
  const ask = (ms) => {
    const t = now() + ms;
    if (over || (timer && due <= t + 5)) return;
    if (timer) cancel(timer);
    due = t;
    timer = later(() => idle(pass, { timeout: 250 }), ms);
  };
  const finish = () => { end = Math.min(end, now() + 4000); };
  const watcher = own(new Watcher(() => ask(gap)));
  const followed = own(new WeakSet());
  /** Watches an element that is there but not shown yet. */
  const follow = (el) => {
    if (!followed.has(el)) {
      followed.add(el);
      watcher.observe(el, { attributes: true, attributeFilter: ['class', 'style', 'hidden', 'open', 'aria-hidden'] });
    }
    const inner = shadowOf(el);
    if (!inner || followed.has(inner)) return;
    followed.add(inner);
    watcher.observe(inner, { childList: true, subtree: true });
  };
  const pass = () => {
    timer = 0;
    look++;
    const t = now();
    try {
      if (t > end) { over = true; watcher.disconnect(); return; }
      if (bodyOf(document) && innerWidth > 60 && innerHeight > 30) {
        let busy = false;
        const some = docOne(document, RESTS);
        for (let i = 0; i < KNOWN.length; i++) {
          let here = some && REST[i] && docOne(document, REST[i]);
          for (let j = 0; j < NAMES[i].length && !here; j++) here = byId(document, NAMES[i][j]);
          if (here) busy = handle(i, t) || busy;
        }
        busy = frames(t) || busy;
        if (early && stateOf(document) !== 'loading') {
          early = false;
          const list = all(document, '[class*="cookie" i],[id*="cookie" i],[class*="consent" i],[id*="consent" i]');
          for (let i = 0; i < list.length && i < 12; i++) follow(list[i]);
        }
        if (!busy && (!early || t > 1500) && (!framed || (innerWidth > 500 && innerHeight > 300))) strangers(t);
        if (!noticed) lockedAt = locks(rootOf(document)) || locks(bodyOf(document)) ? lockedAt || t : 0;
        else if (gone.length) { for (let i = 0; i < gone.length && loosened < 6; i++) if (visible(gone[i])) { put(gone[i], 'display', 'none'); loosened++; } loosen(); }
      }
    } catch { /* a page that is going away, or one that fights back */ }
    gap = Math.min(1500, Math.max(100 + (t - born) / 20, (now() - t) * 60)); // less and less often, and never more than a sixtieth of the time
  };
  watcher.observe(document, { childList: true, subtree: true });
  // Some notices only change their class or slide in, which nothing tells.
  for (const [name, ...times] of [['DOMContentLoaded', 0, 700], ['load', 50, 700, 2000, 5000, 9000, 15100]]) listen(name, () => { for (const ms of times) later(() => ask(0), ms); });
})();
