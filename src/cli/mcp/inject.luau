if _G.WSyncHeadlessInjected then return "already injected" end
assert(game:GetService("RunService"):IsEdit() and game.PlaceId == PLACE_ID, "Studio changed")
local bytes = game:GetService("EncodingService"):Base64Decode(buffer.fromstring("BUNDLE"))
local root = game:GetService("SerializationService"):DeserializeInstancesAsync(bytes)[1]
assert(root.Name == "WSync" and root:FindFirstChild("Headless"), "Missing WSync headless module")
root.Enabled = false
root:SetAttribute("HeadlessBootId", "BOOT_ID")
local plugin = PluginManager():CreatePlugin()
plugin.Name = "WSync"
root.Parent = plugin
_G.WSyncHeadlessInjected = true
_G.WSyncHeadlessStatus = "connecting"
require(root.Headless)(PORT_NUMBER)
return "injected"
