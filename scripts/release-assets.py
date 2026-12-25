#!/usr/bin/env python3
"""发布辅助：上传附件到草稿 Release，生成 latest.json 与 policy.json。只用标准库。

用法：
  release-assets.py upload <release_id> <文件>...          上传（同名附件先删再传）
  release-assets.py fragment <平台键> <安装包> <签名文件> <输出.json>
  release-assets.py catalog <版本> <片段目录> <minimum> <输出目录>
环境变量：GITHUB_TOKEN、GITHUB_REPOSITORY。
"""
import json, os, sys, urllib.parse, urllib.request, datetime, pathlib

API = 'https://api.github.com'


def req(method, url, data=None, ctype='application/json'):
    r = urllib.request.Request(url, data=data, method=method)
    r.add_header('Authorization', f"Bearer {os.environ['GITHUB_TOKEN']}")
    r.add_header('Accept', 'application/vnd.github+json')
    r.add_header('X-GitHub-Api-Version', '2022-11-28')
    if data is not None:
        r.add_header('Content-Type', ctype)
    with urllib.request.urlopen(r, timeout=600) as resp:
        body = resp.read()
        return json.loads(body) if body else None


def upload(release_id, files):
    repo = os.environ['GITHUB_REPOSITORY']
    existing = {a['name']: a['id'] for a in req('GET', f'{API}/repos/{repo}/releases/{release_id}/assets?per_page=100')}
    for f in files:
        name = pathlib.Path(f).name
        if name in existing:
            req('DELETE', f'{API}/repos/{repo}/releases/assets/{existing[name]}')
        url = f'https://uploads.github.com/repos/{repo}/releases/{release_id}/assets?name={urllib.parse.quote(name)}'
        req('POST', url, pathlib.Path(f).read_bytes(), 'application/octet-stream')
        print('uploaded', name)


def fragment(platform, package, sig, out):
    json.dump({'platform': platform, 'file': pathlib.Path(package).name,
               'signature': pathlib.Path(sig).read_text().strip()}, open(out, 'w'))


def catalog(version, frag_dir, minimum, out_dir):
    repo = os.environ['GITHUB_REPOSITORY']
    base = f'https://github.com/{repo}/releases/download/v{version}'
    now = datetime.datetime.now(datetime.timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ')
    platforms = {}
    for p in sorted(pathlib.Path(frag_dir).glob('*.json')):
        f = json.load(open(p))
        platforms[f['platform']] = {'signature': f['signature'], 'url': f"{base}/{urllib.parse.quote(f['file'])}"}
    if not platforms:
        sys.exit('没有任何平台的升级包签名，不能生成 latest.json')
    notes = f'mobot {version}'
    out = pathlib.Path(out_dir)
    out.mkdir(parents=True, exist_ok=True)
    json.dump({'version': version, 'notes': notes, 'pub_date': now, 'platforms': platforms},
              open(out / 'latest.json', 'w'), ensure_ascii=False, indent=1)
    (out / 'policy.json').write_text(json.dumps({'version': version, 'minimum': minimum, 'notes': notes, 'pub_date': now}, ensure_ascii=False))
    print('platforms:', ', '.join(platforms), '| minimum', minimum)


if __name__ == '__main__':
    cmd, *a = sys.argv[1:]
    {'upload': lambda: upload(a[0], a[1:]), 'fragment': lambda: fragment(*a), 'catalog': lambda: catalog(*a)}[cmd]()
