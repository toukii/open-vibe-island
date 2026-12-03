// This file is part of Open Island (Linux port) - Wayland/Hyprland
// companion for AI coding agents, based on Open Island.
// Project: https://github.com/toukii/open-vibe-island
//
// Copyright (C) 2026 toukii.
// Based on Open Island by Octane0411 and contributors
// (https://github.com/Octane0411/open-vibe-island).
//
// This program is free software: you can redistribute it and/or modify it
// under the terms of the GNU General Public License as published by the
// Free Software Foundation, version 3 of the License.
//
// This program is distributed in the hope that it will be useful, but
// WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the GNU
// General Public License for more details.
//
// You should have received a copy of the GNU General Public License along
// with this program. If not, see <https://www.gnu.org/licenses/>.
//
// SPDX-License-Identifier: GPL-3.0

"use strict";

function decodeEntities(text) {
  return text
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'")
    .replace(/&amp;/g, "&");
}

class Style {
  setProperty(name, value) { this[name] = value; }
  getPropertyValue(name) { return this[name] || ""; }
}

class Element {
  constructor(tagName) {
    this.tagName = tagName.toUpperCase();
    this.children = [];
    this.parentNode = null;
    this.attributes = [];
    this.style = new Style();
    this.listeners = Object.create(null);
    this._text = "";
    this._innerHTML = "";
    this.offsetHeight = 0;
    this.clientWidth = 0;
    this.scrollWidth = 0;
    this.classList = {
      add: (...names) => {
        const values = new Set(this.className.split(/\s+/).filter(Boolean));
        names.forEach((name) => values.add(name));
        this.className = Array.from(values).join(" ");
      },
      remove: (...names) => {
        const removed = new Set(names);
        this.className = this.className.split(/\s+/).filter((name) => name && !removed.has(name)).join(" ");
      },
      toggle: (name, force) => {
        const present = this.classList.contains(name);
        if (force === false || (force === undefined && present)) {
          this.classList.remove(name);
          return false;
        }
        this.classList.add(name);
        return true;
      },
      contains: (name) => this.className.split(/\s+/).includes(name),
    };
  }

  setAttribute(name, value) {
    const existing = this.attributes.find((attribute) => attribute.name === name);
    if (existing) existing.value = String(value);
    else this.attributes.push({ name, value: String(value) });
    if (name === "id") this.id = String(value);
  }

  getAttribute(name) {
    const attribute = this.attributes.find((item) => item.name === name);
    return attribute ? attribute.value : null;
  }

  get className() { return this.getAttribute("class") || ""; }
  set className(value) { this.setAttribute("class", value); }
  get childNodes() { return this.children; }

  removeAttribute(name) {
    this.attributes = this.attributes.filter((attribute) => attribute.name !== name);
  }

  insertBefore(child, current) {
    if (child.parentNode) child.parentNode.removeChild(child);
    const index = current ? this.children.indexOf(current) : this.children.length;
    child.parentNode = this;
    this.children.splice(index < 0 ? this.children.length : index, 0, child);
    return child;
  }

  removeChild(child) {
    const index = this.children.indexOf(child);
    if (index >= 0) this.children.splice(index, 1);
    child.parentNode = null;
    return child;
  }

  closest(selector) {
    let node = this;
    while (node) {
      if (node.tagName !== "#TEXT" && matchesSelector(node, selector)) return node;
      node = node.parentNode;
    }
    return null;
  }

  matches(selector) { return matchesSelector(this, selector); }

  appendChild(child) {
    child.parentNode = this;
    this.children.push(child);
    return child;
  }

  addEventListener(type, listener) {
    (this.listeners[type] ||= []).push(listener);
  }

  dispatchEvent(event) {
    event.target ||= this;
    (this.listeners[event.type] || []).forEach((listener) => listener(event));
  }

  set textContent(value) {
    this.children = [];
    this._innerHTML = "";
    this._text = String(value);
  }

  get textContent() {
    return this._text + this.children.map((child) => child.textContent).join("");
  }

  set innerHTML(value) {
    this.children = [];
    this._text = "";
    this._innerHTML = String(value);
    parseHTML(String(value), this);
  }

  get innerHTML() { return this._innerHTML; }

  querySelectorAll(selector) {
    const results = [];
    const visit = (node) => {
      node.children.forEach((child) => {
        if (child.tagName !== "#TEXT" && matchesSelector(child, selector)) results.push(child);
        visit(child);
      });
    };
    visit(this);
    return results;
  }

  querySelector(selector) { return this.querySelectorAll(selector)[0] || null; }
}

function matchesSelector(node, selector) {
  return selector.split(",").some((part) => {
    const segments = part.trim().split(/\s+/);
    if (!matchesSimple(node, segments[segments.length - 1])) return false;
    let ancestor = node.parentNode;
    for (let index = segments.length - 2; index >= 0; index -= 1) {
      while (ancestor && !matchesSimple(ancestor, segments[index])) ancestor = ancestor.parentNode;
      if (!ancestor) return false;
      ancestor = ancestor.parentNode;
    }
    return true;
  });
}

function matchesSimple(node, selector) {
  if (selector === "*") return true;
  if (selector.startsWith(".")) return (node.getAttribute("class") || "").split(/\s+/).includes(selector.slice(1));
  if (selector.startsWith("#")) return node.id === selector.slice(1);
  const attribute = /^\[([^\]]+)\]$/.exec(selector);
  if (attribute) return node.getAttribute(attribute[1]) !== null;
  return node.tagName === selector.toUpperCase();
}

function parseHTML(html, root) {
  const stack = [root];
  const tokens = html.match(/<!--[\s\S]*?-->|<[^>]+>|[^<]+/g) || [];
  tokens.forEach((token) => {
    if (token.startsWith("<!--")) return;
    if (token.startsWith("</")) {
      if (stack.length > 1) stack.pop();
      return;
    }
    if (token.startsWith("<")) {
      const match = /^<([a-zA-Z0-9-]+)([^>]*)>$/.exec(token);
      if (!match) return;
      const node = new Element(match[1]);
      const attributes = match[2];
      const pattern = /([a-zA-Z_:][-a-zA-Z0-9_:.]*)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+)))?/g;
      let attribute;
      while ((attribute = pattern.exec(attributes))) {
        node.setAttribute(attribute[1], decodeEntities(attribute[2] ?? attribute[3] ?? attribute[4] ?? ""));
      }
      stack[stack.length - 1].appendChild(node);
      if (!token.endsWith("/>") && !["BR", "HR", "IMG", "INPUT", "META", "LINK"].includes(node.tagName)) stack.push(node);
      return;
    }
    const text = new Element("#text");
    text.textContent = decodeEntities(token);
    stack[stack.length - 1].appendChild(text);
  });
}

class Document {
  constructor(ids) {
    this.elements = Object.create(null);
    ids.forEach((id) => {
      const element = new Element(id === "completion-card" ? "article" : "div");
      element.setAttribute("id", id);
      this.elements[id] = element;
    });
    this.body = new Element("body");
    this.listeners = Object.create(null);
  }

  addEventListener(type, listener) {
    (this.listeners[type] ||= []).push(listener);
  }

  dispatchEvent(event) {
    (this.listeners[event.type] || []).forEach((listener) => listener(event));
  }

  getElementById(id) { return this.elements[id] || null; }
  createElement(tagName) { return new Element(tagName); }
}

module.exports = { Document, Element };
