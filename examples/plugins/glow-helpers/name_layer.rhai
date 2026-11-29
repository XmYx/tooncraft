// Name the current layer after the tool's "name" argument.
let layer = shot().layer;
layer.name = ARGS.name;
print(`named ${layer.name}`);
