extends GutTest
# The parity exporter dispatcher only accepts names that have a tools/parity/<name>.gd module.

const Dispatcher := preload("res://tools/parity_export.gd")


func test_unknown_name_is_refused() -> void:
	assert_false(Dispatcher.is_known("no_such_exporter"))
	assert_false(Dispatcher.is_known(""))
	assert_false(Dispatcher.is_known("../neutral_export"))
