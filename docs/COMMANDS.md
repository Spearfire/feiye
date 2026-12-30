# Command contract

Every front end talks to the app through `dispatch(name, args) -> JSON | bytes`.
Errors are `{ code, message }`; `message` is shown to the user as is, so it is a plain sentence.

Conventions
- Pages are 0-based. `pages` is an array of page indexes; omitted or null means all pages.
- Coordinates are raw PDF user space (points, origin bottom-left, page `/Rotate` **not** applied).
  `Rect = [x0,y0,x1,y1]`, `Point = [x,y]`, `Quad = [TL,TR,BL,BR]` points. Colours are `"#rrggbb"`; null means none.
- `Font = { family, bold, italic }` (`content_engine::Font`). `family` is a name from `font.list`, or `sans`, `serif` or `mono`.
- Object ids travel as strings: `"12 0"`.
- Optional args may be omitted. Every arg below marked `?` is optional and has a sensible default.
- Commands that change the document return after the display is refreshed. The UI re-reads `doc.state`
  after each mutating command, so mutating commands only return what is stated here.
- Long jobs accept `job?: string`; they emit `job {id,done,total}` events and can be cancelled with `job.cancel`.

## Core: doc.*, page.sizes/geometry/render/lift/text/web_links, text.*, search.pages, settings.*, recent.*, image.size {path} -> {width,height}

Their arguments are the structs in `commands/document.rs` and `commands/view.rs` of app_engine.
```
doc.history {doc} -> {steps:string[],at}   (every step oldest first; `at` of them are in the document now)
doc.go {doc,to} -> State   (undoes or redoes until `to` steps are in the document)
doc.revert {doc} -> State   (back to how it was opened)
doc.facts {doc} -> {signed,pictures,hidden:bool}   (whether there is anything to work on; what has nothing to do is greyed out)
page.lift {doc,page,scale,turns?=0,ids? | content?,only?:bool=false,patch?} -> f32 scale, i32 left, i32 top, u32 width, u32 height, RGBA rows
  What is dragged: the page without it, or with `only` the thing alone on nothing. `ids` are comments or fields, `content` is text or a picture of the page.
```

## annot (crate siren_engine)
```
Annot = { id, page, kind, rect, quads?:Quad[], points?:Point[], strokes?:Point[][],
  color, fill, text_color, opacity, width, dash:"solid"|"dashed"|"dotted",
  line_ends?:[LineEnd,LineEnd], font?:Font, font_size?, align?:"left"|"center"|"right", rotation?,
  contents, author, subject, created, modified (ISO), reply_to?:id, status?:string,
  locked, hidden, printable, icon?:string, stamp?:string, file_name?, measure?:Measure, editable:boolean }
kind = note highlight underline squiggly strikeout caret replace textbox callout typewriter ink line arrow
  square circle polygon polyline cloud stamp file redact distance perimeter area angle other
LineEnd = none open_arrow closed_arrow open_arrow_reversed closed_arrow_reversed circle square diamond butt slash
Measure = { scale: number (real units per point of 1/72 inch, also on pages that count in another unit), unit: string, precision: integer, label?: string (computed, e.g. "12.50 cm") }
NewAnnot = Annot without id/created/modified/status/editable; everything but page and kind is optional.
  Extra: image_path? | image_data? (base64 PNG/JPEG, alpha kept) for stamp; file_path? for file; overlay_text? for redact.
annot.list    {doc, page?}                         -> Annot[]   (links, widgets and popups are not listed)
annot.add     {doc, annots:NewAnnot[]}             -> Annot[]   (one undo step)
annot.update  {doc, id? | ids?, patch:Partial<Annot>} -> Annot[]     (moving `rect` moves/scales points, quads and strokes)
  A `typewriter` whose rect is empty starts at that point, on the side it is aligned to, and gets as wide as its lines.
annot.move    {doc, ids, dx, dy}                   -> Annot[]
annot.duplicate {doc, ids, page, dx, dy}          -> Annot[]   (copies with their looks, moved by dx, dy)
annot.delete  {doc, ids}                           (also replies, popups and grouped partners)
annot.reply   {doc, id, contents, author}          -> Annot
annot.status  {doc, id, state:"None"|"Accepted"|"Cancelled"|"Completed"|"Rejected", author}
annot.erase   {doc, page, points:Point[], radius}  -> changed ids (splits ink strokes where the eraser passed)
annot.flatten {doc, pages?, forms?:bool=false}     -> count
annot.export  {doc, path, format:"xfdf"|"fdf"}     -> count
annot.import  {doc, path}                          -> count (xfdf or fdf, by content)
annot.summary {doc, path, format:"pdf"|"html"|"txt"|"csv", sort:"page"|"author"|"date"|"kind"}
annot.stamps  {}                                   -> { id, label, category:"standard"|"sign"|"dynamic", color, svg }[]
annot.save_attachment {doc, id, path}
```

## measure (crate argus_engine)
Every value comes from here, shown while drawing or written on the page.
```
measure.label {kind:"distance"|"perimeter"|"area"|"angle", points:Point[], measure:Measure, unit} -> "12.50 m²"   (`unit` from page.geometry; an angle is end, corner, end)
measure.snap  {doc, page, at:Point, reach}  -> {at:Point, kind:"corner"|"crossing"|"middle"|"line"} | null   (the best place of the drawing within `reach`)
```

## fill, font (crates argus_engine and content_engine)
```
fill.place {doc, page, at:Point, reach, font?:Font} -> {inside:Rect|null, line:Rect|null, capitals}
  What is printed around a point: the inside of the box, or the upper edge of the line to write on, at most `reach` below. `capitals` is the height of capital letters at size 1.
font.list  {} -> {name, bundled, bold, italic}[]   (the fonts that come with the app, then the TrueType fonts of the PC that may be embedded for editing)
font.file  {name, bold, italic} -> bytes   (only fonts that come with the app)
```

## form (crate sphinx_engine)
```
Field = { id (widget), name, label, kind:"text"|"checkbox"|"radio"|"combo"|"list"|"button"|"signature", page, rect,
  value: string | string[] | null (checkbox/radio: selected on-value or null), on_value?, options:{value,label}[],
  read_only, required, multiline, password, comb, max_len?, editable (combo free text), multi_select,
  font_size (0=auto), align, text_color, border_color, fill_color, border_width,
  format?: Format, range?:[min|null,max|null], calculate?: {op:"sum"|"product"|"average"|"min"|"max", fields:string[]} | {expr:string},
  has_custom_script: bool, signed: bool, tab_index }
Format = {type:"number",decimals,separator:0..4,negative:0..4,currency,prepend} | {type:"percent",decimals,separator}
  | {type:"date",pattern} | {type:"time",pattern} | {type:"special",which:"zip"|"zip4"|"phone"|"ssn"} | {type:"mask",mask}
form.info    {doc} -> { fields:number, xfa:"none"|"static"|"dynamic" }
form.list    {doc} -> Field[] (tab order)
form.set     {doc, name, value} -> Field[]  (all widgets that changed incl. calculated ones; validates + formats; error `invalid` explains what is expected)
form.reset   {doc, names?}
form.export  {doc, path, format:"fdf"|"xfdf"|"csv"|"json"|"txt"} ; form.import {doc, path} -> count
form.fill    {doc, label, values:[name,value][]} -> count  (one step; what does not fit is left alone)
form.collect {files:{path?,doc?,password?}[], path, format:"xlsx"|"csv", job?} -> {forms, fields, left:{name,reason}[]}  (one row for every file)
form.create  {doc, fields:Partial<Field>[] (name,kind,page,rect required)} -> Field[]
form.update  {doc, id, patch} -> Field ; form.delete {doc, ids}
form.flatten {doc, pages?} -> count
```

## edit (crate vulcan_engine)
```
page.rotate {doc,pages?,degrees} page.delete {doc,pages} page.move {doc,pages,to} page.duplicate {doc,pages}
page.insert_blank {doc,at,width,height,count?} page.insert_file {doc,at,path,password?,pages?}  (PDF or image) -> count
page.replace {doc,pages,path,password?,from?} page.extract {doc,pages,path,separate?,delete_after?} -> string[] paths
page.split {doc,dir,prefix?,mode:{every:n}|{max_mb:n}|{bookmarks:true}|{ranges:[a,b][]}} -> string[]
page.straighten {doc,pages?,job?} -> number of pages that leaned
scan.run {doc?,at?,straighten?,job?} -> {pages, doc?:DocState}  (Windows' own scan dialog; no pages when it is called off)
page.crop {doc,pages?,rect?:Rect|null (null resets),margins?:[top,right,bottom,left]} (margins as displayed)
page.resize {doc,pages?,width,height,scale_content?}
page.labels {doc} -> string[] ; page.label_ranges {doc} -> the ranges of page.set_labels, or null ; page.set_labels {doc,ranges:{from,style:"decimal"|"roman"|"ROMAN"|"alpha"|"ALPHA"|"none",prefix?,start?}[]}
doc.save {doc,path?,copy?,compact?,force?} -> State   (fails with code "changed" when another program wrote to the file meanwhile; `force` saves anyway)
doc.merge {files:({path,password?}|{doc})&{pages?}[],bookmarks?=true,job?} -> State (new unsaved session; open documents count as they are on screen)
doc.probe {path,password?} -> {page_count}
doc.new {width,height,pages?} -> State
decor.header_footer {doc,pages?,texts:{tl,tc,tr,bl,bc,br},font?,size?,color?,margins?:[t,r,b,l],start?} tokens {page} {pages} {date} {title} {file} {bates}
decor.watermark {doc,pages?,text?,image_path?,font?,size? (0=fit),color?,opacity?,angle?,scale?,position?:"center"|"tl"|"tc"|"tr"|"cl"|"cr"|"bl"|"bc"|"br",behind?,tile?}
decor.background {doc,pages?,color?,image_path?,opacity?}
decor.bates {doc,pages?,prefix?,suffix?,digits?=6,start?=1,position?="br",font?,size?,color?}
decor.list {doc} -> ("header_footer"|"watermark"|"background"|"bates")[] ; decor.remove {doc,kind}
outline.get {doc} -> Item[] ; outline.set {doc,items:Item[]}
outline.from_headings {doc,job?} -> count  (replaces the bookmarks) ; outline.contents {doc,title?,levels,at?=0,job?} -> pages added  (from the bookmarks, or from the headings when there are none)
  Item = {title,page?:number,y?:number,url?,bold?,italic?,color?,open?,children:Item[]}
attach.list {doc} -> {id,name,description,size,modified}[] ; attach.add {doc,path,description?} attach.save {doc,id,path} attach.delete {doc,id}
layer.list {doc} -> {id,name,visible,locked,group?}[] ; layer.set {doc,id,visible}
link.check {doc,page,rect,url} -> string|null   (why a link may be a trick, compared with the words it lies on)
link.list {doc,page} -> {id,rect,target:{page,y?}|{url}|{file}|{action:string}|{blocked:string}}[]
link.add {doc,page,rect,target} link.update {doc,id,rect?,target?} link.delete {doc,ids}
info.get {doc} -> {title,author,subject,keywords,creator,producer,created,modified,version,file_size,page_sizes:{width,height,count}[],
  tagged,linearized,conformance?:string,signed,has_form,has_javascript,fonts:{name,type,embedded,subset}[],custom:{}}
info.set {doc,title?,author?,subject?,keywords?,open_page?,layout?,mode?}
content.objects {doc,page} -> {id,kind:"text"|"image"|"path",rect,text?,font?,size?,color?,editable,reason?}[]
content.add_text {doc,page,rect,text,font?,size?,color?,align?} content.add_image {doc,page,rect,path}
content.edit_text {doc,page,id,text,font?,size?,color?} content.move {doc,page,id,rect} content.delete {doc,page,ids} content.replace_image {doc,page,id,path}
content.replace {doc,query,with,only?:[page,start],job?} -> {replaced, missed, long:page[]}  (one step; `missed` runs over two lines or cannot be edited, `long` pages have a line that became too long)
```

## security (crates cerberus_engine, lethe_engine, veritas_engine)
```
Permissions = {print:"none"|"low"|"high", change:"none"|"assemble"|"fill"|"comment"|"any", copy:bool, accessibility:bool}
security.get {doc} -> {protected, has_open_password, has_owner_password, algorithm, permissions, pending:bool, people:number|null (how many it is locked to)}
security.set {doc, open_password? ("" removes the one the document has; leaving it out then fails), owner_password?, permissions, algorithm?:"aes256"|"aes128", encrypt_metadata?=true}  (applied on save)
security.lock {doc, owners:certificate[], others:certificate[], permissions}  (applied on save; only the holders of these certificates can open it, and the permissions limit the others)
security.remove {doc}
sign.identities {} -> {id,name,issuer,email,expires,source:"file"|"windows",path?,expired,receives:bool (documents can be locked to it),certificate}[]
sign.people {} -> identity[]   (other people's certificates that Windows keeps)
sign.read_people {paths (.cer, .crt, .pem)} -> identity[]
sign.share {identity:id, path}   (writes the public certificate)
sign.create_identity {name,organization?,unit?,email?,country?,path (.p12),password,bits?=2048,years?=5} -> identity
sign.add_identity {path,password} -> identity (path remembered, password never stored)
sign.apply {doc, identity:id, password?, path (output file), page?, rect?, field?, reason?, location?,
  certify?:1|2|3, timestamp_url?, lock?:bool, appearance?:{show_name,show_date,show_reason,show_location,show_dn,show_labels:bool,image_path?,image_data?}} -> State
sign.timestamp {doc, path (output file), url} -> State   (document timestamp, RFC 3161; sends only a checksum)
sign.preserve {doc, path (output file), url} -> State   (keeps certificates and revocation proofs for every signature in the file and seals them with a timestamp; asks the issuers named in the certificates)
sign.list {doc} -> Signature[]
  Signature = {field,page?,rect?,signer,issuer,email,time,time_source:"timestamp"|"claimed",reason,location,certified?:1|2|3,
   status:"valid"|"unknown"|"invalid", trust:"trusted"|"self_signed"|"untrusted"|"expired"|"revoked", covers_whole_file:bool, changes:string[], message, algorithm, chain:{subject,issuer,from,to}[]}
sign.clear {doc, field}
redact.apply {doc, color?="#000000"} -> {regions,pages}          (applies all `redact` annotations; purges old revisions)
redact.effect {doc,page,rect,effect:"blur"|"pixelate"|"blackout"|"whiteout",strength?:1..100=50}   (real destruction of the content below)
redact.matches {doc, patterns, custom?, match_case?, whole_word?, regex?, look?: {overlay_text?, fill?, text_color?, align?}} -> {matches, wordless}   (marks everything found and applies it in one step; wordless: pages with no text to search)
redact.patterns {} -> {id,label}[] ; redact.find {doc,patterns:string[],custom?:string[] (words),match_case?,whole_word?,regex?:bool (for the words),from?,to?} -> SearchHit[]
hidden.find {doc,job?} -> {suspects:{page:number|null (not on a page),start,end (as in page.text),rects,why:"invisible"|"same_color"|"covered"|"tiny"|"outside"|"different"|"link" (text is its address)|"instruction",text,shows:string|null (what the page shows instead),instruction:bool (speaks to an AI)}[],compared:bool}   (text that programs read but people do not see; compared: false without text recognition)
sanitize.inspect {doc} -> {id,label,count,detail}[] ; sanitize.apply {doc,items:string[]} -> {removed}
```

## convert (crate mercury_engine)
```
export.images {doc,dir,name (pattern with {name} {page}),format:"png"|"jpg"|"tiff"|"webp"|"bmp",pages?,dpi?=150,color?:"rgb"|"gray"|"mono" (one bit, shades become dots),
   quality?=85,multipage?:bool (tiff),transparent?:bool (png/webp),annotations?=true,job?} -> string[]
export.file {doc,path,format:"txt"|"html"|"docx"|"rtf"|"md"|"csv"|"svg"|"pdf_image"|"pdf_17"|"pdfa2b"|"pdfx4",pages?,options?:{dpi?,layout?:bool,page_breaks?:bool,profile?:path of the press's ICC profile (pdfx4; default: the document's own)},job?} -> string[]
export.pdf {doc,path,pages?,version?:"1.4"|"1.5"|"1.6"|"1.7"|"2.0" (default: as is),flatten?,sanitize?,reduce?:bool,protect?:the fields of security.set,job?} -> string[]   (a new file; the open document stays as it is)
export.extract_images {doc,dir,pages?,min_size?=16,job?} -> string[]
optimize.audit {doc} -> {category,bytes}[] ; optimize.run {doc,preset?:"light"|"balanced"|"strong",image_dpi?,image_quality?,gray?,remove_thumbnails?,remove_unused?,flatten_forms?,job?} -> {before,after}
inks.profiles {doc} -> {own?:name of the press profile inside the document,installed:{name,path}[]} ; inks.profile {path} -> {name,path}   (refuses files that are not for a CMYK press)
inks.render {doc,page,width,profile?:path} -> bytes: u32 length of the JSON {inks:{name,color}[],width,height,complete:bool}, the JSON, then width*height bytes for every ink, 0 none to 255 full
create.from_images {paths,page?:"image"|"a4"|"letter",orientation?:"auto"|"portrait"|"landscape",margin?=0,fit?:"fit"|"fill"|"actual",job?} -> State
compare.run {a,b,mode:"text"|"visual",job?} -> {summary:{added,removed,changed,pages_added,pages_removed},pages:{a?:number,b?:number,changes:{kind:"added"|"removed"|"changed",a_rects:Rect[],b_rects:Rect[],a_text?,b_text?}[]}[]}
```

## access (crate mercury_engine, module tagging)
```
access.check {doc} -> { tagged, language, headings, figures: { id, page|null, rect|null (page space), alt }[], silent_pages: number[], signed }
access.tag   {doc, language, title?, replace?:bool=false, job?} -> { elements }
  Works out headings, paragraphs, lists, tables and pictures as the Word export does, marks the content and writes the
  structure tree. The page looks the same. Refuses signed documents, and tagged ones without `replace`.
access.set   {doc, language?, title?, alt?: {figure id: text}, labels?: {field id: text}}   (one undo step)
```

## batch (crate app_engine)
```
search.folder {dir, query, deep?=true, job?} -> {files:{path,name,folder,hits,more}[], unread:{path,name,reason}[], searched, total, stopped}   (stopping it returns what was found so far)
folder.list {dir, deep?=true} -> path[]   (every PDF in it)
batch.run {files:{path?, doc?, password?}[], steps:{command, args}[], dir, name, format, options, job?}
  -> { name, files: string[], bates: [first, last]|null, note, error }[]
  Runs the same document commands on copies of every file and exports each to `dir`. `name` may hold {name} and {bates}.
  Bates numbers go on from file to file. The originals and existing files are never changed.
```

## print (crates phoenix_engine, platform_engine)
```
print.printers {} -> {id,name,default,status,location}[]     (the last entry is always {id:"pdf"}: "Save as PDF")
print.capabilities {printer} -> {papers:{id,name,width,height,margins:[t,r,b,l]}[] (points),bins:{id,name}[],duplex,color,collate,max_copies,dpis:number[],default_paper,default_dpi}
PrintSettings = {printer,copies=1,collate=true,color:"color"|"gray"="color",save_ink:"off"|"low"|"medium"|"high"="off",keep_text_dark=true,
  pages?:number[],subset:"all"|"odd"|"even"="all",reverse=false,
  layout:{type:"size",mode:"fit"|"fill"|"actual"|"shrink"|"custom",scale?=100,paper_from_pdf?=false}
       | {type:"poster",scale=100,overlap=0.36 (pt->points: 0.005in),cut_marks=false,labels=false,only_large=false}
       | {type:"multiple",cols=2,rows=1,either_way=false (rows and columns may swap to keep pages upright),order:"horizontal"|"horizontal_reversed"|"vertical"|"vertical_reversed"="horizontal",border=false,gap=0}
       | {type:"booklet",subset:"both"|"front"|"back"="both",binding:"left"|"right"|"left_tall"|"right_tall"="left",from?,to?},
  paper?:id,custom_paper?:[w,h],orientation:"auto"|"portrait"|"landscape"="auto",auto_rotate=true,center=true,duplex:"off"|"long"|"short"="off",bin?:id,
  content:"document"|"markups"|"stamps"|"forms_only"="markups",as_image=true,dpi=300,output?:path (for "pdf"),job_name?}
print.layout {doc,settings} -> {sheets,sides,paper:{width,height},margins,scale? (percent),sheet_pages:number[][]}
print.preview {doc,settings,side,width} -> bytes (u32 w, u32 h, RGBA)   exactly what will print, incl. save-ink and grayscale
print.run {doc,settings,job?} -> {sides,pictures:bool (pages became pictures)} ; print.properties {printer} -> bool (opens the driver's own dialog and remembers the result)
platform.info {} -> {os,version,default_pdf_app:bool,scale?} ; platform.reveal {path} ; platform.open_url {url} (http/https/mailto only, refused in lockdown)
text.copy_quietly {text} ; page.copy_quietly {like page.render}   (to the clipboard, but not into its history or onto other devices; Windows only)
platform.set_default_app {} ; ocr.languages {} -> {id,name}[] ; ocr.run {doc,pages?,language?,skip_text_pages?=true,job?} -> {pages} (adds an invisible, searchable text layer)
```

## recovery (crate app_engine)
```
recovery.write {doc} -> bool   (keeps a copy of unsaved work, never in Private Mode; removed again by doc.save and doc.close)
recovery.list {} -> {id,name,path?,time}[]   (left behind by an earlier run)
recovery.open {id,password?} -> State   recovery.drop {ids}
```
