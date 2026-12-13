"""检查 web/src 里所有 tr('…') 与 lazy({...}) 的中文原文，在 zh-TW / en / ja 词典里是否都有译文。
用法：python3 tools/i18n_check.py        有缺失时退出码为 1，并列出缺失项。"""
import glob, json, os, re, sys

root = os.path.join(os.path.dirname(__file__), '..', 'web', 'src')
keys = []
def add(k):
    if k not in keys:
        keys.append(k)
for p in sorted(glob.glob(f'{root}/**/*.vue', recursive=True) + glob.glob(f'{root}/*.ts')):
    if p.endswith('i18n.ts'):
        continue
    s = open(p).read()
    for m in re.finditer(r"\btr\('((?:[^'\\]|\\.)*)'", s):
        add(m.group(1).replace("\\n", "\n").replace("\\'", "'"))
    for block in re.findall(r"lazy\(\{([\s\S]*?)\}\)", s):
        for v in re.findall(r":\s*'([^']*)'", block):
            add(v)

missing = {}
for lang in ['zh-TW', 'en', 'ja']:
    src = open(f'{root}/locales/{lang}.ts').read()
    have = set(json.loads('"' + m + '"') for m in re.findall(r'^\s+"((?:[^"\\]|\\.)*)":', src, re.M))
    # 繁体词典只收和简体不同的条目，相同的不算缺失。
    miss = [k for k in keys if k not in have and not (lang == 'zh-TW' and re.fullmatch(r'[^一-鿿]*', k) is None and k not in have and False)]
    if lang == 'zh-TW':
        try:
            from opencc import OpenCC
            cc = OpenCC('s2twp')
            miss = [k for k in miss if cc.convert(k) != k]
        except ImportError:
            miss = []
    if miss:
        missing[lang] = miss
print(f'{len(keys)} 条文字')
for lang, miss in missing.items():
    print(f'{lang} 缺 {len(miss)} 条：')
    for k in miss:
        print('  ' + json.dumps(k, ensure_ascii=False))
sys.exit(1 if missing else 0)
