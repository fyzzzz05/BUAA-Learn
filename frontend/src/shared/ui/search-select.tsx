import {Fragment, useEffect, useRef, useState} from "react"
import {Search} from "lucide-react"
import {
  Combobox,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxInput,
  ComboboxItem,
  ComboboxList,
  ComboboxTrigger,
} from "./combobox"

export interface SelectOption {
  value: string
  label: string
  description?: string
  search?: string
  group?: string
  displayLabel?: string
  badge?: string
  section?: string
}

interface SelectGroup {
  id: string
  label: string
  description?: string
}

export interface SearchSelectProps {
  id: string
  name: string
  label: string
  placeholder: string
  options: SelectOption[]
  value: string
  compact?: boolean
  resetSearchOnClose?: boolean
  searchable?: boolean
  groups?: SelectGroup[]
  popupSide?: "top" | "bottom"
  popupAlign?: "start" | "center" | "end"
  popupAnchor?: HTMLElement
  onChange: (value: string) => void
  onOpenChange?: (open: boolean) => void
}

export function SearchSelect({
  id,
  name,
  label,
  placeholder,
  options,
  value,
  compact,
  searchable,
  groups,
  popupSide,
  popupAlign = "start",
  popupAnchor,
  onChange,
  onOpenChange,
}: SearchSelectProps): React.JSX.Element {
  const anchor = useRef<HTMLDivElement>(null)
  const input = useRef<HTMLInputElement>(null)
  const groupList = useRef<HTMLDivElement>(null)
  const selected = options.find(item => item.value === value) ?? null
  const [open, setOpen] = useState(false)
  const [group, setGroup] = useState(groups?.[0]?.id ?? "")
  const [query, setQuery] = useState("")
  const display = selected?.displayLabel ?? selected?.label ?? ""
  const visible = groups ? options.filter(item => item.group === group) : options
  const showSearch = searchable ?? (Boolean(groups) || options.length > 6)

  useEffect(() => {
    if (!open) setQuery("")
  }, [open])

  return (
    <div ref={anchor} className={`buaa-combobox ${compact ? "buaa-combobox-compact" : ""}`}>
      <Combobox<SelectOption>
        items={visible}
        value={selected}
        name={name}
        autoHighlight
        itemToStringLabel={item => item.displayLabel ?? item.label}
        itemToStringValue={item => item.value}
        filter={(item, q) =>
          `${item.label} ${item.description ?? ""} ${item.search ?? ""}`
            .toLowerCase()
            .includes(q.trim().toLowerCase())
        }
        inputValue={query}
        onInputValueChange={setQuery}
        onOpenChange={next => {
          if (next) {
            setQuery("")
            if (groups) {
              setGroup(selected?.group ?? groups[0]?.id ?? "")
            }
          }
          setOpen(next)
          onOpenChange?.(next)
        }}
        onValueChange={item => onChange(item?.value ?? "")}
      >
        <ComboboxTrigger
          id={id}
          aria-label={label}
          className={`buaa-combobox-trigger${open ? " is-open" : ""}${!display ? " is-placeholder" : ""}`}
        >
          <span className="buaa-combobox-trigger-text">{display || placeholder}</span>
        </ComboboxTrigger>

        <ComboboxContent
          anchor={popupAnchor ?? anchor}
          side={popupSide}
          align={popupAlign}
          sideOffset={groups ? 8 : 6}
          className={`buaa-combobox-popup${groups ? " replay-course-popup" : ""}${!showSearch ? " is-compact-popup" : ""}`}
          aria-label={`${label}选项`}
        >
          {groups && (
            <div ref={groupList} className="replay-course-groups" role="group" aria-label="课程">
              <div className="replay-course-heading">课程</div>
              {groups.map((item, index) => (
                <button
                  key={item.id}
                  type="button"
                  aria-pressed={item.id === group}
                  onClick={() => {
                    setGroup(item.id)
                    setQuery("")
                    input.current?.focus()
                  }}
                  onKeyDown={event => {
                    if (event.key === "ArrowRight") {
                      event.preventDefault()
                      setGroup(item.id)
                      setQuery("")
                      input.current?.focus()
                    }
                    if (event.key === "ArrowUp" || event.key === "ArrowDown") {
                      event.preventDefault()
                      const next =
                        (index + (event.key === "ArrowDown" ? 1 : -1) + groups.length) % groups.length
                      groupList.current?.querySelectorAll("button")[next]?.focus()
                    }
                  }}
                >
                  {item.label}
                  {item.description && <small>{item.description}</small>}
                </button>
              ))}
            </div>
          )}

          <div className={groups ? "replay-course-options" : "buaa-combobox-pane"}>
            {groups && <div className="replay-course-heading">选择范围</div>}
            {showSearch && (
              <div className="buaa-combobox-popup-search">
                <Search className="buaa-combobox-search-icon" aria-hidden="true" />
                <ComboboxInput
                  ref={input}
                  showTrigger={false}
                  aria-label={`搜索${label}`}
                  placeholder={`搜索${label}…`}
                  onKeyDown={event => {
                    if (groups && open && event.altKey && event.key === "ArrowLeft") {
                      event.preventDefault()
                      groupList.current?.querySelector<HTMLButtonElement>('[aria-pressed="true"]')?.focus()
                    }
                  }}
                />
              </div>
            )}
            <ComboboxEmpty>没有找到匹配的选项</ComboboxEmpty>
            <ComboboxList>
              {(item: SelectOption, index: number) => (
                <Fragment key={item.value}>
                  {item.section &&
                    (index === 0 || visible[index - 1]?.section !== item.section) && (
                      <div className="replay-course-heading" aria-hidden="true">
                        {item.section}
                      </div>
                    )}
                  <ComboboxItem value={item}>
                    <span className="buaa-combobox-option">
                      <strong>{item.label}</strong>
                      {item.description && <small>{item.description}</small>}
                    </span>
                    {item.badge && <span className="replay-course-badge">{item.badge}</span>}
                  </ComboboxItem>
                </Fragment>
              )}
            </ComboboxList>
          </div>
        </ComboboxContent>
      </Combobox>
    </div>
  )
}
