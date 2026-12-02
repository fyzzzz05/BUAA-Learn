import {Fragment,useEffect,useRef,useState} from "react"
import {Combobox, ComboboxContent, ComboboxEmpty, ComboboxInput, ComboboxItem, ComboboxList} from "./combobox"

export interface SelectOption {
 value: string; label: string; description?: string; search?: string
 group?: string; displayLabel?: string; badge?: string; section?: string
}
interface SelectGroup { id: string; label: string; description?: string }
export interface SearchSelectProps {
 id: string; name: string; label: string; placeholder: string; options: SelectOption[]; value: string; compact?: boolean; resetSearchOnClose?: boolean;
 groups?: SelectGroup[]; popupSide?: "top" | "bottom"; popupAnchor?: HTMLElement;
 onChange: (value: string) => void; onOpenChange?: (open: boolean) => void
}
export function SearchSelect({id,name,label,placeholder,options,value,compact,resetSearchOnClose=false,groups,popupSide,popupAnchor,onChange,onOpenChange}: SearchSelectProps): React.JSX.Element {
 const anchor = useRef<HTMLDivElement>(null)
 const input = useRef<HTMLInputElement>(null)
 const groupList = useRef<HTMLDivElement>(null)
 const selected = options.find(item => item.value === value) ?? null
 const [open,setOpen]=useState(false)
 const [group,setGroup]=useState(groups?.[0]?.id ?? "")
 const display = selected?.displayLabel ?? selected?.label ?? ""
 const [query,setQuery]=useState(display)
 useEffect(()=>{if(resetSearchOnClose&&!open)setQuery(display)},[resetSearchOnClose,open,display])
 const visible = groups ? options.filter(item => item.group === group) : options
 return (
      <div ref={anchor} className={`buaa-combobox ${compact ? 'buaa-combobox-compact' : ''}`}>
        <Combobox<SelectOption>
          items={visible}
          value={selected}
          name={name}
          autoHighlight
          itemToStringLabel={item => item.displayLabel ?? item.label}
          itemToStringValue={item => item.value}
          filter={(item, query) => `${item.label} ${item.description ?? ''} ${item.search ?? ''}`.toLowerCase().includes(query.trim().toLowerCase())}
          inputValue={resetSearchOnClose?query:undefined}
          onInputValueChange={resetSearchOnClose?setQuery:undefined}
          onOpenChange={next=>{
            if (groups && next) {
              setGroup(selected?.group ?? groups[0]?.id ?? "")
              if (query === display) setQuery("")
            }
            setOpen(next);onOpenChange?.(next)
          }}
          onValueChange={item => onChange(item?.value ?? '')}
        >
          <ComboboxInput ref={input} id={id} aria-label={label} placeholder={placeholder}
            onKeyDown={event=>{
              if (groups && open && event.altKey && event.key === "ArrowLeft") {
                event.preventDefault()
                groupList.current?.querySelector<HTMLButtonElement>('[aria-pressed="true"]')?.focus()
              }
            }} />
          <ComboboxContent anchor={popupAnchor ?? anchor} side={popupSide} sideOffset={groups ? 8 : 6}
            className={`buaa-combobox-popup${groups ? " replay-course-popup" : ""}`} aria-label={`${label}选项`}>
            {groups && <div ref={groupList} className="replay-course-groups" role="group" aria-label="课程">
              <div className="replay-course-heading">课程</div>
              {groups.map((item,index) => <button key={item.id} type="button" aria-pressed={item.id===group}
                onClick={()=>{setGroup(item.id);setQuery("");input.current?.focus()}}
                onKeyDown={event=>{
                  if (event.key === "ArrowRight") {
                    event.preventDefault()
                    setGroup(item.id);setQuery("");input.current?.focus()
                  }
                  if (event.key === "ArrowUp" || event.key === "ArrowDown") {
                    event.preventDefault()
                    const next = (index + (event.key === "ArrowDown" ? 1 : -1) + groups.length) % groups.length
                    groupList.current?.querySelectorAll("button")[next]?.focus()
                  }
                }}>
                {item.label}{item.description && <small>{item.description}</small>}
              </button>)}
            </div>}
            <div className={groups ? "replay-course-options" : undefined}>
              {groups && <div className="replay-course-heading">选择范围</div>}
              <ComboboxEmpty>没有找到匹配的选项</ComboboxEmpty>
              <ComboboxList>
                {(item: SelectOption, index: number) => <Fragment key={item.value}>
                  {item.section && (index === 0 || visible[index - 1]?.section !== item.section) &&
                    <div className="replay-course-heading" aria-hidden="true">{item.section}</div>}
                  <ComboboxItem value={item}>
                    <span className="buaa-combobox-option"><strong>{item.label}</strong>
                      {item.description && <small>{item.description}</small>}
                    </span>
                    {item.badge && <span className="replay-course-badge">{item.badge}</span>}
                  </ComboboxItem>
                </Fragment>}
              </ComboboxList>
            </div>
          </ComboboxContent>
        </Combobox>
      </div>
 )
}
