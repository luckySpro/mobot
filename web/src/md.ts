/** 极简 Markdown：先整体转义，再处理代码块、行内代码、粗体、标题、列表和链接。不渲染任何原始 HTML。 */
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
      for (const line of part.split('\n')) {
        const h = line.match(/^(#{1,4})\s+(.*)$/)
        const ul = line.match(/^\s*[-*]\s+(.*)$/)
        const ol = line.match(/^\s*\d+[.)]\s+(.*)$/)
        if (h) {
          close()
          out.push(`<p class="h">${inline(h[2])}</p>`)
        } else if (ul || ol) {
          const want = ul ? 'ul' : 'ol'
          if (list !== want) {
            close()
            out.push(`<${want}>`)
            list = want
          }
          out.push(`<li>${inline((ul || ol)![1])}</li>`)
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
