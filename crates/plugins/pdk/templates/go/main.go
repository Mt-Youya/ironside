// Package main provides a starter Ironside plugin implementing `ironside:plugin@0.2.0`
// for TinyGo WASI Preview 2 (`-target=wasip2`).
package main

// PluginContext mirrors `ironside:plugin/types.plugin-context`.
type PluginContext struct {
	PluginID            string
	HostAPIVersion      string
	GrantedCapabilities []string
}

// EventEnvelope mirrors `ironside:plugin/types.event-envelope`.
type EventEnvelope struct {
	Topic        string
	SourcePlugin string
	PayloadJSON  string
	TimestampMS  uint64
}

// Plugin holds in-memory guest state across lifecycle callbacks.
type Plugin struct {
	pluginID string
	active   bool
}

var instance = &Plugin{}

// OnInit handles `ironside:plugin/lifecycle.on-init`.
func (p *Plugin) OnInit(ctx PluginContext) error {
	p.pluginID = ctx.PluginID
	return nil
}

// OnActivate handles `ironside:plugin/lifecycle.on-activate`.
func (p *Plugin) OnActivate() error {
	p.active = true
	return nil
}

// OnDeactivate handles `ironside:plugin/lifecycle.on-deactivate`.
func (p *Plugin) OnDeactivate() error {
	p.active = false
	return nil
}

// OnUnload handles `ironside:plugin/lifecycle.on-unload`.
func (p *Plugin) OnUnload() {
	p.active = false
}

// OnEvent handles `ironside:plugin/event-handler.on-event`.
func (p *Plugin) OnEvent(event EventEnvelope) error {
	_ = event
	return nil
}

func main() {
	// WASI Component reactor entrypoint; lifecycle exports are wired via wit-bindgen-go.
	_ = instance
}
