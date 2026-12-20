"use strict";


// -------------------- themes --------------------


const THEMES = ["aoi", "chiaki", "ena", "nadeshiko", "rin"];
document.documentElement.classList.add(THEMES[Math.floor(Math.random() * THEMES.length)]);


// -------------------- interactivity and state initialization --------------------


document.addEventListener("DOMContentLoaded", () => {
    
    // -------------------- state and selectors --------------------
    
    const listNode = document.querySelector(".list");
    const filterNode = document.querySelector(".filter");
    const collator = new Intl.Collator("en", { numeric: true, sensitivity: "base" });
    
    const NON_ASCII_REGEX = /[^\x00-\x7f]/;
    const DIACRITICS_REGEX = /[\u0300-\u036f]/g;
    
    let entries = [];
    let entryIndexByNode = new Map();
    const selectedEntries = new Set();
    
    let filterTimeout;
    let refreshAbortController = null;
    let lastSelectedIndex = -1;
    let isFiltered = false;
    
    // -------------------- core functions --------------------
    
    function cleanText(text) {
        
        return text
            // container
            .replace(/^.+\\/, "")
            // extension
            .replace(/\.[^.]+$/, "")
            // brackets and parens
            .replace(/\[[^\]]*\]\s*|\([^\)]*\)\s*/g, "")
            // episode number
            .replace(/\s*-*\s*\d+\s*$/, "")
            // stray whitespace
            .trim();
        
    }
    
    function sanitize(text) {
        
        if (! NON_ASCII_REGEX.test(text)) return text.toLowerCase();
        
        return text
            // decompose combined characters (é => e + ´)
            .normalize("NFD")
            // remove diacritical marks (https://www.unicode.org/charts/PDF/U0300.pdf)
            .replace(DIACRITICS_REGEX, "")
            .toLowerCase();
        
    }
    
    function clearSelection() {
        
        for (const entry of selectedEntries) {
            entry.selected = false;
            entry.node.removeAttribute("data-selected");
        }
        
        selectedEntries.clear();
        
    }
    
    function getSelectedOrdered() {
        
        if (selectedEntries.size === 0) return [];
        if (selectedEntries.size === 1) return [selectedEntries.values().next().value];
        
        return entries.filter(entry => entry.selected);
        
    }
    
    function applyFilter() {
        
        const criteria = sanitize(filterNode.value);
        
        // nothing to clear and nothing to filter
        if (criteria === "" && ! isFiltered) return;
        
        for (let i = 0; i < entries.length; i++) {
            
            const entry = entries[i];
            const shouldFilter = criteria !== "" && ! entry.search.includes(criteria);
            
            if (entry.filtered !== shouldFilter) {
                entry.filtered = shouldFilter;
                entry.node.toggleAttribute("data-filtered", shouldFilter);
            }
            
            // deselect if filtered out
            if (shouldFilter && entry.selected) {
                entry.selected = false;
                entry.node.removeAttribute("data-selected");
                selectedEntries.delete(entry);
            }
            
        }
        
        isFiltered = criteria !== "";
        
    }
    
    async function refreshList() {
        
        // try to prevent further calls if one is already in flight
        refreshAbortController?.abort();
        refreshAbortController = new AbortController();
        
        try {
            
            const response = await fetch(listNode.dataset.refresh, {
                signal: refreshAbortController.signal
            });
            
            if (! response.ok) throw new Error(await response.text());
            
            // parse
            
            const template = document.createElement("template");
            template.innerHTML = await response.text();
            
            const parsedChildren = template.content.children;
            const newEntries = new Array(parsedChildren.length);
            
            for (let i = 0; i < parsedChildren.length; i++) {
                
                const node = parsedChildren[i];
                const text = node.textContent;
                
                newEntries[i] = {
                    node,
                    text,
                    search: sanitize(text),
                    childCount: node.childElementCount,
                    filtered: false,
                    selected: false,
                };
                
            }
            
            // sort
            
            newEntries.sort((a, b) => a.childCount - b.childCount || collator.compare(a.text, b.text));
            
            // update
            
            const fragment = document.createDocumentFragment();
            const newEntryIndexByNode = new Map();
            
            for (let i = 0; i < newEntries.length; i++) {
                const entry = newEntries[i];
                fragment.appendChild(entry.node);
                newEntryIndexByNode.set(entry.node, i);
            }
            
            listNode.replaceChildren(fragment);
            entries = newEntries;
            entryIndexByNode = newEntryIndexByNode;
            selectedEntries.clear();
            lastSelectedIndex = -1;
            isFiltered = false;
            
            // filter
            
            applyFilter();
            
        } catch (error) {
            
            if (error.name === "AbortError") return;
            
            listNode.replaceChildren();
            entries = [];
            entryIndexByNode.clear();
            selectedEntries.clear();
            lastSelectedIndex = -1;
            isFiltered = false;
            
            alert(error.message);
            
        }
        
    }
    
    // -------------------- event listeners --------------------
    
    // current section
    
    document.querySelector(".sections a:not([href])")
        .addEventListener("click", () => refreshList());
    
    // actions
    
    for (const button of document.querySelectorAll(".actions > button")) {
        button.addEventListener("click", async () => {
            
            const has = (flag) => flag in button.dataset;
            
            // ask for confirmation
            if (has("confirm") && ! confirm("Are you sure you want to proceed?")) return;
            
            const formData = new FormData();
            
            // ask for key
            if (has("key")) {
                const key = prompt("The requested action requires a key");
                if (key === null) return;
                formData.append("key", key);
            }
            
            // ask for value
            if (has("value")) {
                const value = prompt("The requested action requires a value");
                if (value === null) return;
                formData.append("value", value);
            }
            
            // add every selected entry
            for (const entry of getSelectedOrdered()) {
                formData.append("matcher", entry.text);
            }
            
            button.disabled = true;
            
            try {
                
                const response = await fetch(button.dataset.action, { method: "POST", body: formData });
                if (! response.ok) throw new Error(await response.text());
                if (has("refresh")) refreshList();
                
            } catch (error) {
                
                alert(error.message);
                
            } finally {
                
                button.disabled = false;
                
            }
            
        });
    }
    
    // filter
    
    filterNode.addEventListener("input", () => {
        clearTimeout(filterTimeout);
        filterTimeout = setTimeout(applyFilter, 500);
    });
    
    // entry selection
    
    listNode.addEventListener("click", (event) => {
        
        const targetNode = event.target.closest(".list > a");
        if (! targetNode) return;
        
        const targetIndex = entryIndexByNode.get(targetNode);
        if (targetIndex === undefined) return;
        
        const targetEntry = entries[targetIndex];
        if (targetEntry.filtered) return;
        
        if (! event.ctrlKey && ! event.shiftKey) {
            
            // select target and deselect every other entry
            
            clearSelection();
            targetEntry.selected = true;
            targetEntry.node.setAttribute("data-selected", "");
            selectedEntries.add(targetEntry);
            lastSelectedIndex = targetIndex;
            
        } else if (event.ctrlKey && ! event.shiftKey) {
            
            // select target if deselected
            // deselect target if selected
            
            targetEntry.selected = ! targetEntry.selected;
            targetEntry.node.toggleAttribute("data-selected", targetEntry.selected);
            
            if (targetEntry.selected) {
                selectedEntries.add(targetEntry);
            } else {
                selectedEntries.delete(targetEntry);
            }
            
            lastSelectedIndex = targetIndex;
            
        } else if (event.shiftKey) {
            
            // mimic windows explorer behavior
            // shift (without ctrl): replace selection with the range between the anchor and the current target
            // shift + ctrl: keep existing selection, adding the range between the anchor and the current target
            // if target is above anchor, start and end are swapped
            
            if (lastSelectedIndex === -1) {
                lastSelectedIndex = targetIndex;
            }
            
            let start = lastSelectedIndex;
            let end = targetIndex;
            
            if (start > end) [start, end] = [end, start];
            
            if (! event.ctrlKey) {
                clearSelection();
            }
            
            for (let i = start; i <= end; i++) {
                const entry = entries[i];
                if (! entry.filtered && ! entry.selected) {
                    entry.selected = true;
                    entry.node.setAttribute("data-selected", "");
                    selectedEntries.add(entry);
                }
            }
            
        }
        
    });
    
    // copy
    
    document.body.addEventListener("keydown", async (event) => {
        
        // bail if filter input is involved
        if (event.target === filterNode) return;
        
        if (event.ctrlKey && (event.code === "KeyC" || event.code === "KeyX")) {
            
            if (selectedEntries.size === 0) return;
            
            event.preventDefault();
            
            if (! navigator.clipboard) return alert("Clipboard unavailable in this context.");
            
            const clean = event.code === "KeyX";
            const text = getSelectedOrdered()
                .map(entry => clean ? cleanText(entry.text) : entry.text)
                .join("\n");
            
            try {
                
                await navigator.clipboard.writeText(text);
                
            } catch (error) {
                
                alert(error.message);
                
            }
            
        }
        
    });
    
    // -------------------- initialization --------------------
    
    // load current section list entries
    refreshList();
    
});
