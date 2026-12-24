/** 极简 Markdown：先整体转义，再处理代码块、行内代码、粗体、标题、列表、引用、表格和链接。不渲染任何原始 HTML。 */
function esc(s: string) {
  return s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')
}

function inline(s: string) {
  return s
    .replace(/`([^`\n]+)`/g, '<code>$1</code>')
    .replace(/\*\*([^*\n]+)\*\*/g, '<b>$1</b>')
    .replace(/\[([^\]\n]+)\]\((https?:\/\/[^\s)]+)\)/g, '<a href="$2" target="_blank" rel="noopener noreferrer">$1</a>')
}

export function renderMarkdown(src: string): string {
  const cells = (l: string) => l.trim().replace(/^\||\|$/g, '').split('|').map((c) => inline(c.trim()))
  const parts = esc(src).split(/```[^\n]*\n?/)
  return parts
    .map((part, i) => {
      if (i % 2 === 1) return `<pre><code>${part.replace(/\n$/, '')}</code></pre>`
      const out: string[] = []
      let list: 'ul' | 'ol' | null = null
      const close = () => {
        if (list) out.push(`</${list}>`)
        list = null
      }
      const lines = part.split('\n')
      for (let n = 0; n < lines.length; n++) {
        const line = lines[n]
        // 表格：表头行 + 分隔行（|---|---|）。
        if (line.includes('|') && /^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)+\|?\s*$/.test(lines[n + 1] ?? '')) {
          close()
          const rows: string[] = []
          const head = cells(line)
          for (n += 2; n < lines.length && lines[n].includes('|'); n++) rows.push(`<tr>${cells(lines[n]).map((c) => `<td>${c}</td>`).join('')}</tr>`)
          n--
          out.push(`<div class="tbl"><table><thead><tr>${head.map((c) => `<th>${c}</th>`).join('')}</tr></thead><tbody>${rows.join('')}</tbody></table></div>`)
          continue
        }
        if (/^\s*([-*_])(\s*\1){2,}\s*$/.test(line)) {
          close()
          out.push('<hr>')
          continue
        }
        const q = line.match(/^\s*&gt;\s?(.*)$/)
        if (q) {
          close()
          out.push(`<blockquote>${inline(q[1])}</blockquote>`)
          continue
        }
        const h = line.match(/^(#{1,4})\s+(.*)$/)
        const ul = line.match(/^\s*[-*]\s+(.*)$/)
        const ol = line.match(/^\s*(\d+)[.)]\s+(.*)$/)
        if (h) {
          close()
          out.push(`<p class="h">${inline(h[2])}</p>`)
        } else if (ul || ol) {
          const want = ul ? 'ul' : 'ol'
          if (list !== want) {
            close()
            // 列表被空行或说明隔开后接着原来的编号。
            out.push(ol && ol[1] !== '1' ? `<ol start="${Number(ol[1])}">` : `<${want}>`)
            list = want
          }
          out.push(`<li>${inline(ul ? ul[1] : ol![2])}</li>`)
        } else if (line.trim() === '') {
          close()
        } else {
          close()
          out.push(`<p>${inline(line)}</p>`)
        }
      }
      close()
      return out.join('')
    })
    .join('')
}
