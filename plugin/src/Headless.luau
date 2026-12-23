-- Loaded only by the headless MCP bootstrap. No toolbar, widgets, saved
-- connection settings, discovery scans or fallback to a different project.
local root = script.Parent
local Config = require(root.Config)
local Core = require(root.Core)

return function(port: number)
	assert(game:GetService("RunService"):IsEdit(), "Headless sync needs Edit")
	Config.load()
	local core = Core.new("localhost", port)
	core:onPrompt(function(message)
		warn("[WSync] Headless sync requires review in desktop Studio", message)
		return false
	end)
	core:onReady(function()
		_G.WSyncHeadlessStatus = "ready"
	end)
	core:run():catch(function(err)
		_G.WSyncHeadlessStatus = "failed: " .. tostring(err)
		warn("[WSync]", _G.WSyncHeadlessStatus)
		core:stop()
	end)
end
