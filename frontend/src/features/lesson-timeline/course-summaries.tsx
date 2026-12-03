import { Accordion } from "@base-ui/react/accordion"
import { ChevronDown } from "lucide-react"
import { flushSync } from "react-dom"
import { createRoot } from "react-dom/client"

interface CourseSummary {
  id: string
  title: string
  summary: string | null
}

// Base UI composition from https://www.assistant-ui.com/design/components/accordion.
export function mountCourseSummaries(container: HTMLElement, rows: CourseSummary[]): {unmount: () => void} {
  const root = createRoot(container)
  flushSync(() => root.render(
    <Accordion.Root className="replay-summary-accordion">
      {rows.map(row => row.summary
        ? <Accordion.Item key={row.id} value={row.id} className="replay-summary-item">
            <Accordion.Header render={<h4 />} className="replay-summary-header">
              <Accordion.Trigger className="replay-summary-trigger">
                <span>{row.title}</span>
                <ChevronDown aria-hidden="true" size={16} />
              </Accordion.Trigger>
            </Accordion.Header>
            <Accordion.Panel className="replay-summary-panel">{row.summary}</Accordion.Panel>
          </Accordion.Item>
        : <div key={row.id} className="replay-summary-item replay-summary-missing">
            <span>{row.title}</span><span>未取到摘要</span>
          </div>)}
    </Accordion.Root>,
  ))
  return {unmount: () => root.unmount()}
}
